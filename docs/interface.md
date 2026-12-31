# Portable interface

The player uses a single render surface for the menus, table and heads-up
display. The native reference sheet exercises the same widgets, font and
shader without an installed browser, table or ROM.

```sh
cargo run --release --locked -p vpw-render --example ui_showcase -- target/ui-kit.png
```

## Design decisions

The local PlenaGT checkout at `1e2c6bc1` informed the boundaries below.
The implementation here is independent and has no build dependency on that checkout.

| PlenaGT subsystem | Pinball implementation |
| --- | --- |
| `ui-core` parses XML, computes flex and grid layouts with Taffy, retains state and routes focus and capture. | `vpw-ui::interface` retains screen state and rebuilds logical rectangles, semantics and paint commands together. Small Rust functions implement the layouts of the current screens. |
| `game-ui` embeds authored screens and connects signals to game actions. | `Runtime::dispatch` accepts input and data events and returns a semantic snapshot and optional host effect. Each feature has its own module. |
| `ui-render` batches ordered primitives and uses cosmic-text and swash for text. | `vpw-render::ui` draws instanced quads with premultiplied alpha and an embedded glyph atlas. Logical pixels are independent of surface resolution. |
| `ui-assets` prepares assets offline. | `tools/bake_ui_font.py` generates Orbitron coverage and metrics. The renderer draws the flippers, ball, printed lanes and bumpers procedurally. |
| `app-native` supplies viewport, input and platform services. | The current player binds the portable interface to WASM and browser services. The offscreen renderer exercises the native GPU path. |

## Ownership

- Add reusable colors and dimensions in `crates/vpw-ui/src/theme.rs`.
  Keep the six spectrum colors in order. Use cream text on dark blue panels,
  pink for focus, gold for a press and mint for enabled states. Pair color
  with labels or a position change.
- Compose controls in `widgets.rs`. The semantic rectangle and the painted
  control must use the same bounds. Add a screen under `src/interface/`
  and route it from `Interface::page`. Use the same page for hit testing.
- Keep file bodies outside the state tree. The host reads archives, supplies
  metadata, and commits the pending plan only after the apply effect.
  Preview cancellation releases the pending plan. Only visible thumbnails
  are uploaded. Score pixels stay inside the player and renderer.
- `vpw-player` handles cabinet actions, stops simulation clocks while menus
  are open and resets the clock on resume. When a score dock is present,
  the scene projection and composite share the same reduced viewport.
- `web/src/platform` binds the GPU surface, input, file chooser, local
  persistence, audio and update lifecycle. The canvas receives all pointing
  input. The accessibility tree mirrors labels, values and bounds with pointer
  events disabled. Thumbnail requests follow the visible catalog entries.

## Native Android and Vulkan

Android builds select Vulkan for both the presentation surface and offscreen
rendering. The UI and table use the same wgpu device. The browser continues
to use WebGPU or WebGL2. Select the NDK Clang linker for the target API
before building the portable libraries. This Windows example uses API 28
and expects `ANDROID_NDK_HOME` to point at the installed NDK.

```powershell
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$env:ANDROID_NDK_HOME/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android28-clang.cmd"
cargo build --locked --target aarch64-linux-android -p vpw-ui -p vpw-render --lib
```

These libraries still need an Android host to create and recreate the window
surface, forward lifecycle and input events, provide audio and storage, and
package the application. Keep one Rust runtime across surface recreation.
Pass the viewport and contact positions in the same logical units, scaling
physical pixels once at the host boundary.

1. Call `Runtime::pointer` with the phase, stable contact ID and local point.
   Send `cancel` on lost capture. No second click is necessary.
2. Apply any returned cabinet action immediately. A nonempty page response
   carries the same snapshot and effects as `Runtime::dispatch`. Route
   `pickFiles`, `openLink` and `editText` to the platform. Send edited text
   back with `search`. The engine owns navigation, selection and slider steps.
3. Present the current frame with the shared UI renderer. Press feedback
   can request a frame even when the host receives no new page snapshot.

## Volume controls

Settings and the pause menu share a Rust mixer. Tap a track to seek or drag
the chrome handle to adjust it. Move at least 36 logical pixels above or below
the initial contact and drag sideways for one tenth of the usual sensitivity.
The amber FINE label confirms this mode. The yellow tick marks 100% gain.
Master stops there. Machine and Table can reach 120%.

Arrow keys adjust by 0.1 percentage points. Home and End select the limits.
The accessibility peer mirrors the engine's range and percentage. Rust
selects the slider on contact and retains it until release or cancellation,
even if the pointer moves across another slider.

## Gallery and motion

The Play screen builds only the visible cards. It keeps original catalog
indices through filtering, looks up firmware by set name and limits the grid
to three columns and four rows. The Ready filter uses the catalog's known
firmware checks. A successful game launch still depends on the emulator and
the contents of the archive. Card art derives from the table title. A stored
thumbnail replaces the steel ball when available.

The host samples `Runtime::frame_at` with monotonic milliseconds only when
`Runtime::needs_frame` requests a redraw. Screen entrances, selection highlights,
page slides and the home illustration settle on the original paint commands.
Only the loading indicator repeats, with a minimum interval of 85 ms. Input
always targets the final logical rectangles so animations never block actions.
Spatial hosts can use `Runtime::set_motion_enabled(false)` to skip motion.
The artwork lives in `vpw-render/src/ui/cabinet.wgsl` and uses no external images.

### Control feedback

The Rust painter records the draw ranges for keycaps, switch thumbs and
selection lines as it lays out each page. The animation clock only changes
the sampled frame. A press takes 75 ms and the spring return takes 155 ms.
Switches travel for 150 ms and reverse from their last visible positions.
Tab changes stagger the incoming rows over 205 ms while the header and
footer stay in place. When tabs wrap, the selection line retracts on the
old row and grows on the new one.

To preview the controls without loading a table, run this example on a
machine with a native GPU adapter. It drives the same Rust events and
renders a 390 × 780 GIF with a fixed presentation clock.

```sh
cargo run --locked -p vpw-render --example ui_motion -- target/menu.gif
```

## Spatial hosts

Render the frame into an sRGB texture with `UiRenderer::draw`. Transform each
controller ray into local panel space, where the origin is the panel center
and positive Z faces the player. `Panel::project_ray` converts a hit in meters
to logical pixels. Pass the point and stable controller ID to `Runtime::pointer`
for menus and simultaneous cabinet inputs. A host must also supply tracking, texture presentation, file access,
audio and storage. An OpenXR session and a native interactive shell are
outside the current implementation.

The bundled font covers a Latin subset. Unsupported characters use a fallback
glyph. Regeneration requires Python with Pillow, fonttools and brotli.
Production builds consume the checked-in atlas and metrics.

## Verification

```sh
cargo test --locked -p vpw-ui
cargo test --release --locked -p vpw-render --lib pause_panel -- --ignored
npm --prefix web run build
npm --prefix web test -- --workers=1
```

The GPU test needs a native adapter. Rebuild the WASM bindings before testing
browser changes. Set `VPW_TABLE` and `VPW_ROM` to a local VPX file and its
firmware archive to include the integrated player test. Set
`VPW_TEST_PREVIEW=1` in a separate run to test the production service worker.
