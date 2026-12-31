//! JNI calls are serialized on the Activity's render thread. Keep the engine
//! local to that thread because the scripting runtime owns Rc values.
use crate::application::{Application, MAX_TICKS, SAMPLES_PER_MS};
use jni::{
    JNIEnv,
    objects::{JClass, JFloatArray, JObject, JString},
    sys::{jfloat, jint, jlong, jstring},
};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use serde_json::Value;
use std::{cell::RefCell, ptr};
use vpw_render::TableRenderer;

struct SurfaceWindow(NativeWindow);
impl HasWindowHandle for SurfaceWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}
impl HasDisplayHandle for SurfaceWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}
struct Host {
    app: Application,
    attached: bool,
    audio: [f32; MAX_TICKS * SAMPLES_PER_MS],
}
thread_local! {static HOST:RefCell<Option<Host>>=const {RefCell::new(None)};}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_vpinball_mobile_MainActivity_nativeSurface(
    mut env: JNIEnv,
    _: JClass,
    surface: JObject,
    root: JString,
    w: jint,
    h: jint,
    density: jfloat,
) {
    let result = HOST.with_borrow_mut(|slot| -> Result<(), String> {
        let (w, h) = (w.max(1) as u32, h.max(1) as u32);
        let (width, height) = (w as f32 / density, h as f32 / density);
        // SAFETY: the Activity passes a live android.view.Surface and waits
        // for nativeDetach before returning from surfaceDestroyed.
        let window = || {
            unsafe {
                NativeWindow::from_surface(
                    env.get_native_interface().cast(),
                    surface.as_raw().cast(),
                )
            }
            .map(SurfaceWindow)
            .ok_or("Invalid Android surface")
        };
        if let Some(host) = slot {
            if host.attached {
                host.app.renderer.resize(w, h);
            } else {
                host.app
                    .renderer
                    .attach(window()?.into(), w, h)
                    .map_err(|e| e.to_string())?;
            }
            host.app.resize(width, height).map_err(|e| e.to_string())?;
            host.attached = true;
        } else {
            let scale = crate::application::resolution::initial_scale(
                vpw_ui::graphics::Graphics::MEDIUM,
                density,
            );
            let renderer = pollster::block_on(TableRenderer::new_scaled(window()?, w, h, scale))
                .map_err(|e| e.to_string())?;
            let path: String = env.get_string(&root).map_err(|e| e.to_string())?.into();
            let app = Application::new(renderer, path.into(), width, height)
                .map_err(|e| e.to_string())?;
            *slot = Some(Host {
                app,
                attached: true,
                audio: [0.; MAX_TICKS * SAMPLES_PER_MS],
            });
        }
        Ok(())
    });
    if let Err(e) = result {
        let _ = env.throw_new("java/lang/IllegalStateException", e);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_vpinball_mobile_MainActivity_nativeDetach(_: JNIEnv, _: JClass) {
    HOST.with_borrow_mut(|slot| {
        if let Some(host) = slot {
            host.attached = false;
            host.app.renderer.detach_surface();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_vpinball_mobile_MainActivity_nativeDestroy(_: JNIEnv, _: JClass) {
    HOST.with_borrow_mut(|slot| *slot = None);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_vpinball_mobile_MainActivity_nativeEvent(
    mut env: JNIEnv,
    _: JClass,
    kind: JString,
    payload: JString,
) -> jstring {
    HOST.with_borrow_mut(|slot| {
        let host = slot.as_mut()?;
        let kind: String = env.get_string(&kind).ok()?.into();
        let payload: String = env.get_string(&payload).ok()?.into();
        match host.app.event(&kind, serde_json::from_str(&payload).ok()?) {
            Ok(Value::Null) => None,
            Ok(effect) => Some(env.new_string(effect.to_string()).ok()?.into_raw()),
            Err(e) => {
                host.app.report(e.to_string());
                None
            }
        }
    })
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_vpinball_mobile_MainActivity_nativeFrame(
    env: JNIEnv,
    _: JClass,
    now: jlong,
    out: JFloatArray,
) -> jint {
    HOST.with_borrow_mut(|slot| {
        let Some(host) = slot.as_mut().filter(|h| h.attached) else {
            return 0;
        };
        match host.app.frame(now as u64, &mut host.audio) {
            Ok(0) => 0,
            Ok(n) => {
                if env
                    .set_float_array_region(&out, 0, &host.audio[..n])
                    .is_ok()
                {
                    n as jint
                } else {
                    0
                }
            }
            Err(e) => {
                host.app.report(e.to_string());
                0
            }
        }
    })
}
