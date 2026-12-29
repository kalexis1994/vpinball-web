//! Optional local ROM backend for the Windows simulator. PinMAME is process-global.
//! ABI: src/libpinmame/libpinmame.h (a979b50, win64). Only the supplied zip is
//! visible to the emulator. No keyboard, internal ball simulator or saved audits.
use libloading::Library;
use std::{
    ffi::CString,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, mpsc},
    time::Duration,
};

mod callbacks;
use callbacks::{Clock, Config, Ptr};
use std::rc::Rc;
type Read = unsafe extern "C" fn(i32) -> i32;
type Write = unsafe extern "C" fn(i32, i32);

static EXCLUSIVE: Mutex<()> = Mutex::new(());

fn is_theatre_of_magic(set: &str) -> bool {
    matches!(set, "tom_13" | "tom_14hb")
}

struct SessionDir(PathBuf);
impl Drop for SessionDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) struct Board {
    fence: unsafe extern "C" fn(f64),
    time: f64,
    pub(super) stalled: bool,
    stop: unsafe extern "C" fn(),
    switch: Read,
    write: Write,
    coil: Read,
    lamp: Read,
    mech: Read,
    gi: Read,
    elapsed: f64,
    period: f64,
    clock: Arc<Clock>,
    resume: Option<mpsc::Sender<()>>,
    frames: mpsc::Receiver<f64>,
    sam: bool,
    pub(super) spike1: Option<vpw_spike1::Game>,
    _library: Library,
    _dir: Rc<SessionDir>,
    _lock: Rc<MutexGuard<'static, ()>>,
}

impl Board {
    pub(super) fn open(set: &str, zip: &[u8]) -> Result<Self, String> {
        let _lock = EXCLUSIVE.try_lock().map_err(|_| "PinMAME already in use")?;
        let path = std::env::var_os("VPW_PINMAME_DLL")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("set VPW_PINMAME_DLL to the absolute path of a trusted pinmame64.dll")?;
        let root = std::env::temp_dir().join(format!("vpw-pinmame-{}", std::process::id()));
        let io = |e: std::io::Error| e.to_string();
        fs::create_dir(&root).map_err(io)?;
        let dir = Rc::new(SessionDir(root));
        for folder in ["roms", "nvram", "cfg"] {
            fs::create_dir(dir.0.join(folder)).map_err(io)?;
        }
        fs::write(dir.0.join("roms").join(format!("{set}.zip")), zip).map_err(io)?;
        let lock = Rc::new(_lock);
        // A new WPC-S/95 set halts at Factory Settings Restored until
        // power is cycled. Only reuse the NVRAM of this isolated session.
        if set != "twenty4_150" && vpw_spike1::find(set).is_none() {
            let mut first = Self::boot(set, &path, dir.clone(), lock.clone())?;
            if is_theatre_of_magic(set) {
                // The VPX script closes the door and the always-closed contact
                // immediately after Run. They also need to be present on first boot.
                first.set(22, true);
                first.set(24, true);
            }
            first.advance_frames(if is_theatre_of_magic(set) { 45. } else { 12. })?;
        }
        Self::boot(set, &path, dir, lock)
    }

    fn boot(
        set: &str,
        path: &PathBuf,
        dir: Rc<SessionDir>,
        _lock: Rc<MutexGuard<'static, ()>>,
    ) -> Result<Self, String> {
        let base = format!("{}\\", dir.0.display());
        let cfg = Config::new(&base)?;
        let (frame, frames) = mpsc::channel();
        let (resume, rx) = mpsc::channel();
        let clock = Arc::new(Clock::new(frame, rx));
        let name = CString::new(set).map_err(|e| e.to_string())?;
        // SAFETY: explicitly configured, trusted x64 library with the ABI above.
        // Resolve all functions before starting. Library and callbacks outlive Stop.
        let mut board = unsafe {
            let lib = Library::new(path).map_err(|e| e.to_string())?;
            macro_rules! api {
                ($symbol:literal, $ty:ty) => {
                    *lib.get::<$ty>(concat!("Pinmame", $symbol, "\0").as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            let stop = api!("Stop", unsafe extern "C" fn());
            let fence = api!("SetTimeFence", unsafe extern "C" fn(f64));
            let switch = api!("GetSwitch", Read);
            let write = api!("SetSwitch", Write);
            let coil = api!("GetSolenoid", Read);
            let lamp = api!("GetLamp", Read);
            let mech = api!("GetMech", Read);
            let gi = api!("GetGI", Read);
            let run = api!("Run", unsafe extern "C" fn(*const i8) -> i32);
            let userdata = api!("SetUserData", unsafe extern "C" fn(Ptr));
            (api!("SetConfig", unsafe extern "C" fn(*const Config)))(&cfg);
            (api!("SetHandleKeyboard", unsafe extern "C" fn(i32)))(0);
            (api!("SetHandleMechanics", unsafe extern "C" fn(i32)))(i32::from(
                is_theatre_of_magic(set) || vpw_spike1::find(set).is_some(),
            ));
            if vpw_spike1::find(set).is_some() {
                (api!("SetSolenoidMask", unsafe extern "C" fn(i32, u32)))(2, 2);
            }
            userdata(Arc::as_ptr(&clock).cast_mut().cast());
            let code = run(name.as_ptr());
            if code != 0 {
                userdata(std::ptr::null_mut());
                return Err(format!("PinMAME {set}: status {code}"));
            }
            Self {
                stop,
                fence,
                stalled: false,
                time: 1.,
                switch,
                write,
                coil,
                lamp,
                mech,
                gi,
                elapsed: 0.,
                period: 0.,
                clock,
                resume: Some(resume),
                frames,
                sam: set == "twenty4_150",
                spike1: vpw_spike1::find(set),
                _library: lib,
                _dir: dir,
                _lock,
            }
        };
        board.period = board.next_frame()?;
        unsafe {
            (board.fence)(board.time);
        }
        Ok(board)
    }

    fn next_frame(&self) -> Result<f64, String> {
        self.frames
            .recv_timeout(Duration::from_secs(10))
            .ok()
            .filter(|p| p.is_finite() && *p > 0.0)
            .ok_or_else(|| format!("PinMAME did not deliver a frame at {}", self.time))
    }

    pub(super) fn advance(&mut self, dt: f64) {
        if !self.stalled
            && let Err(error) = self.advance_frames(dt)
        {
            self.stalled = true;
            log::error!("{error}");
        }
    }

    fn advance_frames(&mut self, dt: f64) -> Result<(), String> {
        self.elapsed += dt;
        while self.elapsed >= self.period {
            self.elapsed -= self.period;
            self.time += self.period;
            // SetTimeFence disables wall-clock throttling. Leave one second
            // of slack for the CPU timeslice crossing the mixer boundary.
            unsafe {
                (self.fence)(self.time + 1.0);
            }
            self.resume
                .as_ref()
                .ok_or("PinMAME stopped")?
                .send(())
                .map_err(|_| "PinMAME disconnected")?;
            self.period = self.next_frame()?;
        }
        Ok(())
    }
    pub(super) fn dmd(&self) -> Vec<u8> {
        self.clock.pixels()
    }
    pub(super) fn switch(&self, n: i32) -> bool {
        self.valid_switch(n) && unsafe { (self.switch)(n) != 0 }
    }
    pub(super) fn sequential_lamps(&self) -> bool {
        self.sam || self.spike1.is_some()
    }
    pub(super) fn mechanism(&self, index: i32) -> i32 {
        if !(0..8).contains(&index) {
            return 0;
        }
        unsafe { (self.mech)(index) }
    }
    pub(super) fn lamp_level(&self, n: u8) -> f32 {
        if self.spike1.is_some() {
            return (unsafe { (self.lamp)(n.into()) }).clamp(0, 255) as f32 / 255.0;
        }
        u8::from(self.lamp(n)) as f32
    }
    pub(super) fn coil_level(&self, n: u8) -> f32 {
        if self.spike1.is_some() && (1..=32).contains(&n) {
            return (unsafe { (self.coil)(n.into()) }).clamp(0, 255) as f32 / 255.0;
        }
        u8::from(self.coil(n)) as f32
    }
    pub(super) fn diagnostic_switches(&self) -> (i32, i32) {
        if self.spike1.is_some() {
            (110, 111)
        } else if self.sam {
            (-1, 0)
        } else {
            (7, 8)
        }
    }
    fn valid_switch(&self, n: i32) -> bool {
        if self.spike1.is_some() {
            return matches!(n, 1..=95 | 101..=116 | 121..=131);
        }
        if self.sam {
            (-7..=88).contains(&n)
        } else {
            (1..=118).contains(&n)
        }
    }
    pub(super) fn set(&self, n: i32, on: bool) -> bool {
        if !self.valid_switch(n) {
            return false;
        }
        unsafe { (self.write)(n, on as i32) };
        true
    }
    pub(super) fn coil(&self, n: u8) -> bool {
        unsafe { (self.coil)(n.into()) != 0 }
    }
    pub(super) fn lamp(&self, n: u8) -> bool {
        unsafe { (self.lamp)(n.into()) != 0 }
    }
    pub(super) fn gi(&self) -> Vec<f32> {
        (0..5)
            .map(|i| unsafe { ((self.gi)(i) != 0) as u8 as f32 })
            .collect()
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        self.resume.take();
        unsafe {
            (self.fence)(0.0);
        }
        // Release the parked callback before joining the thread.
        unsafe {
            (self.stop)();
        }
    }
}
