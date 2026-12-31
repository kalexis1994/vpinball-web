//! Exercise the mobile application on a real Vulkan swap chain without a phone.
mod workload;

use super::*;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::{num::NonZeroIsize, ptr};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

struct Window(NonZeroIsize);
impl Window {
    fn hidden(width: u32, height: u32) -> Self {
        // SAFETY: STATIC is a predefined class. The window stays on this test thread.
        let raw = unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                width as i32,
                height as i32,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        Self(NonZeroIsize::new(raw as isize).unwrap())
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner, retained by the surface until release.
        unsafe {
            DestroyWindow(self.0.get() as _);
        }
    }
}
impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let mut handle = Win32WindowHandle::new(self.0);
        // SAFETY: a null module name returns the running executable's HINSTANCE.
        handle.hinstance = NonZeroIsize::new(unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(ptr::null()) as isize
        });
        // SAFETY: the borrowed HWND lives as long as this wrapper.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}
impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

fn tap(app: &mut Application, id: &str) -> Value {
    let page = app.ui.page.as_ref().unwrap();
    let [x, y, w, h] = page
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("Missing {id} in {}", page.name))
        .rect;
    let mut effect = Value::Null;
    for kind in ["down", "up"] {
        effect = app
            .event("pointer", json!([kind, 1, x + w / 2., y + h / 2.]))
            .unwrap();
    }
    effect
}

struct PrivateStorage(PathBuf);

impl Drop for PrivateStorage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn storage_with_scripts() -> PrivateStorage {
    let root = std::env::temp_dir().join(format!(
        "vpw-mobile-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let storage = PrivateStorage(root.clone());
    fs::create_dir(root.join("scripts")).unwrap();
    for file in fs::read_dir(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/src/scripts"
    ))
    .unwrap()
    {
        let file = file.unwrap();
        fs::copy(file.path(), root.join("scripts").join(file.file_name())).unwrap();
    }
    storage
}

struct LoadingTimes {
    open_ms: f64,
    first_frame_ms: f64,
    longest_call_ms: f64,
    callbacks: u32,
}

fn launch(app: &mut Application, now: u64, audio: &mut [f32]) -> LoadingTimes {
    use std::time::{Duration, Instant};
    tap(app, "launch:0");
    let start = Instant::now();
    let mut longest = Duration::ZERO;
    let mut callbacks = 0;
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "Loading timed out"
        );
        let before = Instant::now();
        app.frame(now + start.elapsed().as_millis() as u64, audio)
            .unwrap();
        let call = before.elapsed();
        longest = longest.max(call);
        callbacks += 1;
        if app.ui.state.screen == Screen::Game {
            assert!(callbacks >= 3);
            return LoadingTimes {
                open_ms: start.elapsed().as_secs_f64() * 1000.,
                first_frame_ms: call.as_secs_f64() * 1000.,
                longest_call_ms: longest.as_secs_f64() * 1000.,
                callbacks,
            };
        }
        assert_eq!(app.ui.state.screen, Screen::Loading);
        std::thread::sleep(Duration::from_millis(16).saturating_sub(call));
    }
}

#[test]
#[ignore = "Needs a Vulkan GPU, WGPU_BACKEND=vulkan and VPW_ANDROID_TABLE"]
fn mobile_vulkan_round_trip() {
    assert_eq!(std::env::var("WGPU_BACKEND").unwrap(), "vulkan");
    let source = PathBuf::from(std::env::var_os("VPW_ANDROID_TABLE").unwrap());
    let storage = storage_with_scripts();
    let root = &storage.0;
    let renderer =
        pollster::block_on(TableRenderer::new(Window::hidden(720, 1560), 720, 1560)).unwrap();
    let mut app = Application::new(renderer, root.clone(), 360., 780.).unwrap();
    let mut audio = [0.; MAX_TICKS * SAMPLES_PER_MS];
    app.frame(1000, &mut audio).unwrap();
    tap(&mut app, "settings");
    tap(&mut app, "content");
    assert_eq!(tap(&mut app, "files"), json!(["pickFiles"]));
    fs::copy(&source, root.join("incoming.tmp")).unwrap();
    app.event(
        "incoming",
        json!(source.file_name().unwrap().to_str().unwrap()),
    )
    .unwrap();
    tap(&mut app, "apply");
    app.frame(1100, &mut audio).unwrap();
    assert_eq!(app.ui.state.model.catalog.tables.len(), 1);
    tap(&mut app, "export:0");
    assert_eq!(
        tap(&mut app, "save-bundle"),
        json!(["save", source.file_name().unwrap().to_str().unwrap()])
    );
    app.event(
        "bundle",
        json!(["saved", "copy.vpb", source.metadata().unwrap().len()]),
    )
    .unwrap();
    tap(&mut app, "cancel");
    tap(&mut app, "home");
    app.frame(1200, &mut audio).unwrap();
    launch(&mut app, 1300, &mut audio);
    app.last_ms = Some(1384);
    assert!(app.session.as_ref().unwrap().game.machine().is_running());
    for i in 0..16 {
        app.frame(1400 + i * 16, &mut audio).unwrap();
    }
    tap(&mut app, "pause");
    assert_eq!(app.ui.state.screen, Screen::Pause);
    tap(&mut app, "monitor");
    app.frame(2000, &mut audio).unwrap();
    app.renderer.detach_surface();
    app.renderer
        .attach(Window::hidden(720, 1560).into(), 720, 1560)
        .unwrap();
    app.resize(360., 780.).unwrap();
    app.frame(3000, &mut audio).unwrap();
    tap(&mut app, "resume");
    assert_eq!(app.frame(5000, &mut audio).unwrap(), 0);
    assert_eq!(app.frame(5016, &mut audio).unwrap(), 16 * SAMPLES_PER_MS);
    assert_eq!(
        app.frame(5116, &mut audio).unwrap(),
        MAX_TICKS * SAMPLES_PER_MS
    );
    app.event("suspend", Value::Null).unwrap();
    tap(&mut app, "resume");
    assert_eq!(app.frame(9000, &mut audio).unwrap(), 0);
    assert_eq!(app.frame(9017, &mut audio).unwrap(), 17 * SAMPLES_PER_MS);
    tap(&mut app, "pause");
    tap(&mut app, "quit");
    assert!(app.session.is_none());
    assert_eq!(app.ui.state.screen, Screen::Home);
    let state = root
        .join("state")
        .join(crate::library::table_hash(&source).unwrap());
    assert!(state.join("values.json").is_file());
}
