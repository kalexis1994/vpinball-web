//! Frame synchronization and display callbacks for libpinmame.h (Win64).
use std::sync::{Mutex, mpsc};
pub(super) type Ptr = *mut std::ffi::c_void;

#[repr(C)]
pub(super) struct Config {
    audio_format: i32,
    rate: i32,
    path: [u8; 512],
    state: Ptr,
    display_available: Ptr,
    display: unsafe extern "system" fn(i32, Ptr, *const [i32; 7], Ptr),
    audio_available: unsafe extern "system" fn(*const AudioInfo, Ptr) -> i32,
    audio: unsafe extern "system" fn(Ptr, i32, Ptr) -> i32,
    unused: [Ptr; 7],
}

#[repr(C)]
struct AudioInfo {
    format: i32,
    channels: i32,
    rate: f64,
    fps: f64,
    samples: i32,
    size: i32,
}

impl Config {
    pub(super) fn new(path: &str) -> Result<Self, String> {
        if !path.is_ascii() || path.len() >= 512 {
            return Err("invalid PinMAME temporary path".into());
        }
        let mut config = Self {
            audio_format: 0,
            rate: 44100,
            path: [0; 512],
            state: std::ptr::null_mut(),
            display_available: std::ptr::null_mut(),
            display,
            audio_available: available,
            audio,
            unused: [std::ptr::null_mut(); 7],
        };
        config.path[..path.len()].copy_from_slice(path.as_bytes());
        Ok(config)
    }
}

// Each frame blocks until the player has finished its physics ticks. Only
// the timing supplied by the mixer is used, the sample buffer stays private.
pub(super) struct Clock {
    frame: mpsc::Sender<f64>,
    resume: Mutex<mpsc::Receiver<()>>,
    dmd: Mutex<[u8; 4096]>,
    timing: Mutex<(f64, i32)>,
}
impl Clock {
    pub(super) fn new(frame: mpsc::Sender<f64>, resume: mpsc::Receiver<()>) -> Self {
        Self {
            frame,
            resume: Mutex::new(resume),
            dmd: Mutex::new([0; 4096]),
            timing: Mutex::new((0., 0)),
        }
    }
    pub(super) fn pixels(&self) -> Vec<u8> {
        self.dmd.lock().unwrap_or_else(|e| e.into_inner()).to_vec()
    }
}

// SAFETY: Board holds an Arc until PinmameStop joins the emulation thread.
// The library passes that same context to every callback. All mutation is
// synchronized and callbacks never unwind across the DLL boundary.
unsafe extern "system" fn available(info: *const AudioInfo, ctx: Ptr) -> i32 {
    let clock = unsafe { &*ctx.cast::<Clock>() };
    let info = unsafe { &*info };
    if let Ok(mut timing) = clock.timing.lock() {
        *timing = (1.0 / info.fps, info.samples);
    }
    info.samples
}
unsafe extern "system" fn audio(_: Ptr, _: i32, ctx: Ptr) -> i32 {
    let clock = unsafe { &*ctx.cast::<Clock>() };
    let Ok((period, samples)) = clock.timing.lock().map(|t| *t) else {
        return 0;
    };
    if clock.frame.send(period).is_ok()
        && let Ok(resume) = clock.resume.lock()
    {
        let _ = resume.recv();
    }
    samples
}
unsafe extern "system" fn display(_: i32, data: Ptr, layout: *const [i32; 7], ctx: Ptr) {
    // PinMAME brightness mode supplies one byte per DMD dot.
    unsafe {
        if !data.is_null()
            && !layout.is_null()
            && let [14, _, _, _, 128, 32, _] = *layout
            && let Ok(mut dmd) = (*ctx.cast::<Clock>()).dmd.lock()
        {
            *dmd = *data.cast::<[u8; 4096]>();
        }
    }
}
