# VPINBALL for Android

This ARM64 preview uses a native Vulkan surface and the same Rust UI, renderer,
table parser, scripts, physics and machine emulators as the web player.
The Java activity owns the surface lifetime, schedules frames, forwards touch
contacts and text input, streams stereo audio and opens Android document pickers.
The APK contains no tables, ROMs, WebView, JavaScript or WebAssembly.

## Build a local test APK

Install Python 3, Rust with Cargo, JDK 21, Android SDK platform 36,
Build Tools 36.0.0 and Android NDK r27d. Set `JAVA_HOME`, `ANDROID_HOME`
and `ANDROID_NDK_HOME` to their installation directories. From the repository root run

```sh
rustup target add aarch64-linux-android
python tools/build_android.py
```

The script signs `target/android/VPINBALL-android-arm64.apk` with the local
Android debug key and verifies the signature and 16 KiB alignment. Keep that
key for in-place updates. This key is for testing only.

## Try it on a phone

Install the APK on an ARM64 Vulkan device running Android 9 or later.
With an authorized device and Android Platform Tools, run

```sh
adb install -r target/android/VPINBALL-android-arm64.apk
```

1. Copy a self-contained `.vpb` to the phone. Include the ROM if the table needs one.
2. Open **Settings → Content → Add VPB**, select the file and confirm **Add all**.
3. Return to the library and tap **Play**. Use **5** to add credit, **1** to start
   and pull down the plunger. Touch both flippers to check simultaneous input.
4. Pause, switch graphics presets, rotate the phone and background the app.
   Resume and check the score, flippers and audio.
5. **Export as Bundle** copies the original imported file. Removing a table
   from Content removes the private copy. Files selected through Android stay
   outside the app. Settings, script values and supported machine NVRAM live
   in private storage and are excluded from exports.

## Scope and tests

The first build targets touch input and self-contained bundles. Loose VPX/ZIP
import, external multimedia playback, the shader benchmark, adaptive resolution
and hardware controller mapping still require native integration. The starting
graphics preset is Medium. Large imports and table loading can stall rendering.

The optional Windows Vulkan test uses a hidden native window and a temporary
private library. It exercises the Rust host, including surface replacement.
The second test simulates 20 seconds of play and checks ROM execution and
non-silent audio. Run these with a local ROM-based table in PowerShell.

```powershell
$env:WGPU_BACKEND = "vulkan"
$env:VPW_ANDROID_TABLE = "C:\path\to\table.vpb"
$env:RUST_MIN_STACK = "16777216"
cargo test --locked -p vpw-android -- --ignored --nocapture
```

The desktop tests do not exercise Android's document provider, touch events,
audio output, process lifecycle or the phone's Vulkan driver.
