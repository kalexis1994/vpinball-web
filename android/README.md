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

This preview targets touch input and self-contained bundles. Loose VPX/ZIP
import, external multimedia playback, the shader benchmark and hardware
controller mapping still require native integration.

Medium starts with adaptive resolution enabled. The 3D scene uses up to two
physical pixels per logical pixel on each axis before the preset scale applies.
For example, a 360 × 780 panel at 85% starts at 612 × 1326 on displays with
density 2 or higher. The UI and final composite keep the surface resolution.
MSAA remains at 4× where supported. During play the renderer can reduce
reflections and scene resolution when delivered frames fall below 50 per
second. Disable adaptive resolution to apply the chosen percentage directly
to the physical surface.

The host keeps the latest missed display callback and runs up to 50 ticks
per frame. Each integer millisecond maps to one tick, including the 8 and
9 ms intervals at 120 Hz. Outstanding time carries over within a 250 ms
limit. Sustained rates below 20 FPS can still slow the game. Pausing or
resizing clears the backlog.

Bundle reading, geometry preparation, static GPU uploads and the initial
textures for flashers and moving parts run on workers.
Large imports, script initialization and final scene binding can still stall
the render thread.

The optional Windows Vulkan test uses a hidden native window and a temporary
private library. It exercises the Rust host, including surface replacement.
The second test simulates 20 seconds of play and checks ROM execution and
non-silent audio. Run these with a local ROM-based table in PowerShell.

```powershell
$env:WGPU_BACKEND = "vulkan"
$env:VPW_ANDROID_TABLE = "C:\path\to\table.vpb"
$env:RUST_MIN_STACK = "16777216"
cargo test --locked -p vpw-android -- --ignored --nocapture --skip profile_mobile_workload
```

The desktop tests do not exercise Android's document provider, touch events,
audio output, process lifecycle or the phone's Vulkan driver.

## Profile active play on desktop Vulkan

Use the same three environment variables above. Choose a ROM-based bundle
that accepts the standard coin, start, plunger and flipper controls. Run the
workload separately so another test does not compete for the GPU.

```powershell
$env:VPW_MOBILE_HZ = "60"
cargo test --profile android --locked -p vpw-android --lib profile_mobile_workload -- --ignored --nocapture
```

The test uses the Android optimization profile on Windows. It copies the
bundle to temporary local storage before timing, opens it through the Rust
launcher and drives the touch controls. It fast-forwards 14 seconds of startup
with ROM, audio and script ticks, then renders up to 25 simulated seconds.
It targets four seconds of active samples and rejects runs with less than one
second of motion. A free ball must be moving inside the playfield on consecutive
frames. This excludes the shooter lane and most trough motion.

Each `VPW_MOBILE` line contains one JSON report. All three runs use a
360 × 780 logical panel, the Medium preset and different physical surface
sizes. The 720 × 1560 case models a 2× pixel ratio. All runs use native Vulkan.
Set `VPW_MOBILE_HZ` to `120` to change the simulated callback cadence.
Every regular frame checks the number of physics ticks against the elapsed
integer milliseconds, even before active sampling begins.

- `frameCallMs` includes the desktop swap chain wait. The requested cadence
  advances simulation time independently of wall time.
- `openMs` measures the entire launch. `loadingCallbacks` counts render calls
  during launch, `longestLoadingCallMs` records the longest one and
  `firstFrameMs` measures the call that presents the first game frame.
- `physicsMs`, `romMs` and `eventsTimersMs` measure the fixed ticks.
  `stepWithAudioMs` already includes those phases. It and `syncMs` use
  the player's periodic telemetry.
- GPU query results arrive asynchronously and may describe a nearby frame.
  Empty distributions indicate missing samples. CPU and GPU times overlap.
- `stall` injects a 100 ms callback gap followed by three regular callbacks.
  It compares actual native game ticks to the web clock and a bounded
  catch-up clock. The clock comparison does not launch a browser.

These numbers measure the desktop hardware. They cannot predict phone FPS,
thermal throttling or Android compositor and audio scheduling.
