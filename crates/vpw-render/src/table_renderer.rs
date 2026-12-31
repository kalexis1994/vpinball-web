//! The complete renderer on top of a surface: what the browser uses.
//!
//! It brings together the WebGPU context, the pipeline, the depth texture and
//! the uploaded scene, and draws frames. It is the equivalent of the original's
//! `Renderer` (`src/renderer/Renderer.cpp`, 3,523 lines) cut down to what a
//! player needs.

use crate::camera::Camera;
use crate::dynamic::DynamicParts;
use crate::flashers::Flashers;
use crate::lights::Lights;
use crate::pipeline::TablePipeline;
use crate::post::Post;
use crate::scene::{GpuScene, SceneStats};
use crate::{FrameError, GpuContext, GpuInitError};
use vpw_math::Vec3;
use wgpu::util::DeviceExt;
mod benchmark;
mod media_panel;
pub use benchmark::{BenchmarkReport, ShaderBenchmark};

/// The light shader reads the camera matrix and the lamp rows. Geometry
/// belongs to the table and a flat bake temporarily overwrites the target.
#[derive(Default)]
struct TransmissionCache {
    target: Option<wgpu::TextureView>,
    projection: vpw_math::Mat4,
    lamps: Vec<(usize, crate::lights::GpuLight)>,
}

pub struct TableRenderer {
    graphics: vpw_ui::graphics::Graphics,
    ui: Option<crate::ui::UiRenderer>,
    media_panel: Option<media_panel::MediaPanel>,
    transmission: TransmissionCache,
    gpu: GpuContext,
    pipeline: TablePipeline,
    /// The buffers and passes between the table and the screen. It owns the
    /// depth buffer too, since both are sized to the window.
    post: Post,
    reflection_cache: crate::reflection::ReflectionCache,
    scene: Option<GpuScene>,
    /// The table's own backdrop picture, ready to draw. `None` when the table
    /// named none, or named one that would not decode — and then the frame is
    /// cleared to a colour instead, the way the original falls back
    /// (`Renderer.cpp:921`).
    backdrop: Option<crate::overlay::Backdrop>,
    /// The environment the table asked for, kept aside while a room of the
    /// player's choosing stands in for it. See [`Self::set_environment`].
    table_env: Option<crate::env::EnvMap>,
    /// The pieces that move. `None` until a table is loaded, and also for a
    /// table with nothing that moves.
    dynamic: Option<DynamicParts>,
    lights: Lights,
    /// The strobes and flash domes, and on a 10.8 table the display. Empty
    /// until a table is loaded, and for a table without any.
    flashers: Flashers,
    pub camera: Camera,
    /// Where the player is looking from, and what that framing was worked out
    /// against. Kept so the view survives a resize and a table reload.
    view: crate::camera::View,
    /// A display drawing that arrived before there was a texture the right
    /// size for it. Applied when the scene is next built.
    pending_display: Option<crate::segments::Raster>,
    framing: Option<(vpw_table::geometry::Bounds, vpw_table::backbox::Backbox)>,
    /// Whether the head in `framing` is one we built and therefore one the
    /// front view has to keep in shot. A table that models its own is framed
    /// on its own parts, the way its author framed it.
    built_head: bool,
    /// The score on the backdrop, for a table that brings one. See
    /// [`crate::overlay`] and [`Self::backdrop_hides_head`].
    overlay: Option<crate::overlay::ScoreOverlay>,
    /// The score windows on the head. See [`Self::head_windows`].
    head_windows: Vec<vpw_table::backbox::HeadWindow>,
    /// The camera the table's author set up, for the views that have one.
    authored: Option<vpw_table::geometry::AuthoredView>,
    /// What the original's own camera is fitted to. See
    /// [`vpw_table::geometry::Scene::legacy_bounds`].
    legacy: Vec<Vec3>,
    /// And the one for a cabinet. See [`vpw_table::geometry::Scene::cabinet`].
    cabinet: Option<vpw_table::geometry::AuthoredView>,
    /// Corners of what really stands on the playfield. See `Scene::occupied`.
    occupied: Vec<Vec3>,
    machine_corners: Vec<Vec3>,
    /// The player's day/night, when they have set one; the table's own
    /// otherwise. The original's `SceneLighting` in `Mode::User`
    /// (`Renderer.cpp:377-398`): the player's level *replaces* the table's
    /// `m_globalEmissionScale`. The knob exists because plenty of tables are
    /// authored dark on purpose — F-14 asks for 0.08 — and how dark a room a
    /// player wants to sit in is the player's business.
    day_night: Option<f32>,
    table_lighting: Option<vpw_table::geometry::LightingSettings>,
    /// Whether the playfield reflection probe runs. See
    /// [`Self::set_reflection_enabled`].
    reflection_enabled: bool,
    /// The flat engine, when the player asked for it. Its bake follows the
    /// camera and the lighting; anything that moves either invalidates it.
    /// See [`crate::flat`].
    flat: Option<crate::flat::Flat>,
    flat_on: bool,
    /// The fraction of the surface the scene is drawn at, as last set. See
    /// [`Self::set_render_scale`] for why this is remembered.
    render_scale: f32,
}

mod upload;
use upload::StaticResources;
pub use upload::UploadedTable;

impl TableRenderer {
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuInitError> {
        Self::new_scaled(target, width, height, 1.).await
    }

    /// Allocate the HDR, MSAA and depth targets at their initial scene size.
    /// The presentable surface and UI always retain full device resolution.
    pub async fn new_scaled(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Result<Self, GpuInitError> {
        let scale = scale.clamp(0.1, 1.);
        let gpu = GpuContext::new(target, width, height).await?;
        // What the passes draw into, decided once from what this device can
        // actually draw into. See [`crate::post::hdr_format`].
        let hdr = gpu.hdr_format;
        // Four samples where the device offers them for the HDR format, one
        // where it does not; the whole scene pass follows the answer.
        let samples = gpu.msaa_samples(hdr);
        log::trace!("MSAA {samples}x");
        let post = Post::new_scaled(
            &gpu.device,
            &gpu.queue,
            hdr,
            gpu.format(),
            samples,
            (width, height),
            scale,
        );
        // The table is drawn into the floating-point buffer, not onto the
        // screen, so both it and the lights are built for that format. Only the
        // final composite targets the surface.
        let mut pipeline = TablePipeline::new(&gpu.device, &gpu.queue, hdr, samples);
        pipeline.set_probes(
            &gpu.device,
            post.transmission_view(),
            post.sampler(),
            post.reflection_view(),
        );
        let lights = Lights::new(&gpu.device, &pipeline, hdr, samples);
        let flashers = Flashers::new(
            &gpu.device,
            &gpu.queue,
            &pipeline.light_frame_layout,
            hdr,
            samples,
        );
        Ok(Self {
            ui: None,
            media_panel: None,
            backdrop: None,
            gpu,
            pipeline,
            post,
            scene: None,
            table_env: None,
            dynamic: None,
            lights,
            flashers,
            camera: Camera::default(),
            occupied: Vec::new(),
            machine_corners: Vec::new(),
            day_night: None,
            table_lighting: None,
            reflection_enabled: true,
            graphics: Default::default(),
            view: crate::camera::View::Front,
            pending_display: None,
            framing: None,
            built_head: true,
            overlay: None,
            head_windows: Vec::new(),
            authored: None,
            legacy: Vec::new(),
            cabinet: None,
            flat: None,
            reflection_cache: Default::default(),
            transmission: Default::default(),
            flat_on: false,
            render_scale: scale,
        })
    }

    /// Switches the flat engine on or off. On, the table is photographed a
    /// few lamps per frame while the real renderer keeps playing, and the
    /// frame switches to the photographs the moment the last lamp is done.
    /// See [`crate::flat`] for what that trades away.
    pub fn set_flat(&mut self, on: bool) {
        if self.flat_on == on {
            return;
        }
        self.flat_on = on;
        if on && self.flat.is_none() {
            self.flat = Some(crate::flat::Flat::new(
                &self.gpu.device,
                &self.pipeline,
                self.gpu.hdr_format,
                self.gpu.msaa_samples(self.gpu.hdr_format),
            ));
        }
        if let Some(flat) = &mut self.flat {
            flat.invalidate();
        }
    }

    /// Whether the flat engine is asked for at all — baking or drawing.
    pub fn flat_enabled(&self) -> bool {
        self.flat_on
    }

    /// Whether the flat engine is drawing the frames right now — on, and
    /// with its bake complete.
    pub fn flat_active(&self) -> bool {
        self.flat_on && self.flat.as_ref().is_some_and(crate::flat::Flat::ready)
    }

    /// The world changed under the photographs; they have to be retaken.
    fn invalidate_flat(&mut self) {
        if let Some(flat) = &mut self.flat {
            flat.invalidate();
        }
    }

    /// Redraws the machine's score display onto its head.
    ///
    /// The image comes from [`crate::segments`], which knows how a digit is
    /// shaped and nothing else — the same drawing the page puts on a floating
    /// canvas when the head is not in shot. One drawing, two destinations, so
    /// the two can never disagree about what the machine is saying.
    ///
    /// The texture is recreated when the size changes and written in place when
    /// it does not, which is almost always: the number of digits is a fact
    /// about the machine and does not move.
    pub fn set_display(&mut self, raster: &crate::segments::Raster) {
        let Some(scene) = &self.scene else { return };
        let Some(tex) = scene.redrawn.get(vpw_table::backbox::DISPLAY_IMAGE) else {
            return;
        };
        if tex.width() != raster.width || tex.height() != raster.height {
            // The first real drawing arrives after a one-pixel placeholder, and
            // a machine with a different display would be a different size
            // again. Rebuilding means a new bind group, which the scene owns,
            // so this is left to the upload path rather than done behind it.
            self.pending_display = Some(raster.clone());
            return;
        }
        self.write_redrawn(vpw_table::backbox::DISPLAY_IMAGE, raster);
        if let Some(panel) = &mut self.media_panel {
            panel.score_changed();
        }
    }

    /// The score windows on the head, when it wears a glass that has them:
    /// each one's picture name and the size it is drawn at. Empty when the
    /// score is on the head's own panel. See
    /// [`vpw_table::backbox::HeadWindow`].
    pub fn head_windows(&self) -> &[vpw_table::backbox::HeadWindow] {
        &self.head_windows
    }

    /// Redraws player `i`'s score into its window on the head. The raster
    /// has to be the window's own size; see [`Self::head_windows`].
    pub fn set_head_window(&mut self, i: usize, raster: &crate::segments::Raster) {
        let Some(hw) = self.head_windows.get(i) else {
            return;
        };
        if hw.size != (raster.width, raster.height) {
            return;
        }
        let name = hw.image.clone();
        self.write_redrawn(&name, raster);
    }

    /// Writes a raster over one of the scene's redrawn textures, which has
    /// to be the same size.
    fn write_redrawn(&mut self, name: &str, raster: &crate::segments::Raster) {
        let Some(scene) = &self.scene else { return };
        let Some(tex) = scene.redrawn.get(name) else {
            return;
        };
        if tex.width() != raster.width || tex.height() != raster.height {
            return;
        }
        self.reflection_cache.texture_changed(name);
        self.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &raster.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(raster.width * 4),
                rows_per_image: Some(raster.height),
            },
            wgpu::Extent3d {
                width: raster.width,
                height: raster.height,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Where the machine's head lands on screen, as `[left, top, width, height]`
    /// in fractions of the canvas.
    ///
    /// So the score can be drawn on the head instead of at a guessed offset
    /// from the top of the window. The guess was wrong the moment the window
    /// changed shape, and it has no way of being right across two views that
    /// frame completely different things.
    ///
    /// `None` when the head is not in shot — behind the camera, or simply not
    /// part of this view — which is the signal to put the score somewhere else
    /// rather than to hide it.
    pub fn backbox_screen_rect(&self) -> Option<[f32; 4]> {
        if !self.view.shows_backbox() {
            return None;
        }
        // With the head behind the backdrop the score is in the picture's
        // own windows, and that is where it is on screen: the first window,
        // which is player one's.
        if self.backdrop_hides_head(self.view) {
            return self
                .overlay
                .as_ref()
                .and_then(|o| o.rects().into_iter().flatten().next());
        }
        // An authored cabinet can have speakers and a blank panel but no
        // surface receiving the ROM's score. Keep the HUD in that case.
        if !self.built_head && !self.flashers.draws_dmd() {
            return None;
        }
        let (_, head) = self.framing?;
        let (w, h) = self.gpu.size();
        let vp = self.camera.view_projection(w as f32 / h as f32);

        let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
        let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
        for corner in head.corners() {
            let clip = vp * corner.extend(1.0);
            // Behind the eye: there is no honest screen position for it, and
            // dividing by a negative `w` gives a confident wrong one.
            if clip.w <= 0.0 {
                return None;
            }
            // Clip space is -1..1 with `y` up; the page counts from the top.
            let x = (clip.x / clip.w + 1.0) * 0.5;
            let y = (1.0 - clip.y / clip.w) * 0.5;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        if max_x <= 0. || max_y <= 0. || min_x >= 1. || min_y >= 1. {
            return None;
        }
        Some([min_x, min_y, max_x - min_x, max_y - min_y])
    }

    /// Whether the head stays out of this view because the table brought a
    /// backdrop.
    ///
    /// The original's desktop mode draws the backdrop picture over the whole
    /// window and no head at all: the picture *is* the backglass, composed by
    /// the author with the playfield standing over its middle. Standing our
    /// own head in front of it covers the art with a panel of noise. So a
    /// table with a backdrop is drawn the original's way — picture, table,
    /// and the score in the picture's own windows — and the head we built is
    /// kept for the cabinet view, which stands you in a room and draws no
    /// picture. See [`vpw_table::backdrop`].
    fn backdrop_hides_head(&self, view: crate::camera::View) -> bool {
        self.media_panel.is_none()
            && self.backdrop.is_some()
            && matches!(view, crate::camera::View::Front)
    }

    /// The score windows on the backdrop, by player, `None` for a player
    /// without one. Empty when the score is on the head instead. See
    /// [`vpw_table::backdrop`].
    pub fn score_window_rects(&self) -> Vec<Option<[f32; 4]>> {
        self.overlay.as_ref().map(|o| o.rects()).unwrap_or_default()
    }

    /// Puts a picture in score window `i`. See [`Self::score_window_rects`].
    pub fn set_score_window(&mut self, i: usize, raster: &crate::segments::Raster) {
        if let Some(o) = &mut self.overlay {
            o.set(
                &self.gpu.device,
                &self.gpu.queue,
                &self.pipeline.backdrop_layout,
                i,
                raster,
            );
        }
    }

    /// Where the playfield and rails land on screen, as `[left, top, width, height]`
    /// in fractions of the canvas — the companion of
    /// [`Self::backbox_screen_rect`], for whoever wants to lay furniture in
    /// the space *beside* the table: in the overhead view a wide window
    /// leaves gutters either side, and that is where the score panel fits
    /// without covering a single flipper.
    pub fn playfield_screen_rect(&self) -> Option<[f32; 4]> {
        let (table, _) = self.framing?;
        let (w, h) = self.gpu.size();
        let vp = self.camera.view_projection(w as f32 / h as f32);
        let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
        let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
        let width = table.size().x;
        let rail = width * (crate::cabinet::HALF_WIDTH - 0.5);
        // The front rail projects wider than the playable surface in perspective.
        for i in 0..4 {
            let corner = Vec3::new(
                if i & 1 == 0 {
                    table.min.x - rail
                } else {
                    table.max.x + rail
                },
                if i & 2 == 0 {
                    table.min.y
                } else {
                    table.max.y + width * crate::cabinet::FRONT_OVERHANG
                },
                width * crate::cabinet::RAIL_HEIGHT,
            );
            let clip = vp * corner.extend(1.0);
            if clip.w <= 0.0 {
                return None;
            }
            let x = (clip.x / clip.w + 1.0) * 0.5;
            let y = (1.0 - clip.y / clip.w) * 0.5;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        Some([min_x, min_y, max_x - min_x, max_y - min_y])
    }

    /// Where the player is looking from.
    pub fn view(&self) -> crate::camera::View {
        self.view
    }

    /// Moves to one of the named views, reframing on whatever is loaded.
    ///
    /// Cheap and idempotent: the framing is a short search over a box the
    /// renderer already has, so a caller can set the view it wants every frame
    /// without having to remember which one is current.
    pub fn set_view(&mut self, view: crate::camera::View) {
        if self.view == view {
            return;
        }
        // Reframing invalidates the flat bake so the saved view always wins.
        self.view = view;
        self.reframe();
    }

    /// Puts the camera back where the current view says it goes.
    ///
    /// Called on a new table and on a resize as well as on a change of view:
    /// the framing depends on the aspect ratio, so a window that changes shape
    /// changes what fits.
    fn reframe(&mut self) {
        // A camera that moved makes every photograph a lie.
        self.invalidate_flat();
        if let Some((table, head)) = self.framing {
            let (width, height) = self.gpu.size();
            let authored = match self.view {
                crate::camera::View::Cabinet => self.cabinet,
                _ => self.authored,
            };
            self.camera = if self.view == crate::camera::View::Front {
                Camera::for_machine(
                    table,
                    head,
                    width as f32 / height.max(1) as f32,
                    &self.machine_corners,
                )
            } else {
                Camera::for_game(
                    self.view,
                    (table.min, table.max),
                    width as f32 / height.max(1) as f32,
                    &self.occupied,
                    authored.unwrap_or_default(),
                    // A custom 3D cabinet needs room for its glass too. Its
                    // nominal head bounds exclude unrelated room geometry.
                    Some(head),
                )
            };
        }
        let (w, h) = self.gpu.size();
        self.layout_backdrop(w as f32 / h.max(1) as f32);
    }

    fn layout_backdrop(&mut self, aspect: f32) {
        let table = self.framing.and_then(|(table, _)| {
            crate::camera::screen_quad(self.camera.view_projection(aspect), table.min, table.max)
        });
        if let (Some(glass), Some(o)) = (&mut self.backdrop, &mut self.overlay) {
            glass.layout(&self.gpu.queue, aspect, o, table);
        }
    }

    /// Where a given view's camera goes, without moving to it.
    ///
    /// Separate from [`Self::reframe`] because one caller wants the camera and
    /// not the consequences: a photograph for the library looks at the machine
    /// from the front for a single frame, and it must not disturb the view the
    /// player is using or throw away a flat bake that took seconds to make.
    fn camera_for(&self, view: crate::camera::View) -> Option<Camera> {
        let (table, head) = self.framing?;
        let head = head.bounds();
        let (w, h) = self.gpu.size();
        // A head we did not build is not ours to frame. It is one of the
        // table's own parts, already in `occupied` at its real extent, and
        // handing it over again as a box would push the machine away to make
        // room for a claim about its corners that is not true. Giving the
        // playfield's own box in its place adds nothing, which is right.
        let head = if self.built_head && !self.backdrop_hides_head(view) {
            (head.min, head.max)
        } else {
            (table.min, table.max)
        };
        // The front view is framed the original's way, on the parts the
        // original frames on. The overhead view is ours, and keeps the finer
        // set: looking straight down, where the tall things *actually* are is
        // worth a couple of per cent of a phone screen.
        let corners = match view {
            crate::camera::View::Front | crate::camera::View::Cabinet => &self.legacy,
            crate::camera::View::Perspective | crate::camera::View::Overhead => &self.occupied,
        };
        let mut camera = Camera::for_authored_view(
            view,
            (table.min, table.max),
            head,
            w as f32 / h as f32,
            corners,
            match view {
                crate::camera::View::Cabinet => self.cabinet,
                _ => self.authored,
            },
        );
        // The front view starts at the table. On most tables there is nothing
        // between the eye and the playfield and this only buys a little depth
        // precision; on a table that models a room around itself there is the
        // room, and its lid hangs over the playfield from every angle this
        // view can take.
        //
        // Whether we built the machine a head has nothing to do with it — the
        // head is at the far end and is never what is in the way — and tying
        // the two together was how The Sopranos ended up choosing between
        // seeing its playfield and having a backglass.
        if matches!(view, crate::camera::View::Front) {
            camera.start_at(&self.legacy);
        }
        Some(camera)
    }

    /// Draws one frame as a photograph of the whole machine, then puts
    /// everything back.
    ///
    /// For the library's card. From the front, because a pinball machine seen
    /// from straight above is a rectangle of artwork and seen from the front
    /// is a *machine* — the head standing over the playfield with its own
    /// backglass lit, which is how anybody would recognise which one it is.
    /// With the full renderer even when the flat engine is on, because a
    /// photograph is worth one frame of the real thing and the flat world
    /// has no camera to move.
    ///
    /// The frame lands on the surface like any other and is gone on the next
    /// one, so whoever asks for this has to take the canvas straight after —
    /// which is exactly what the page does, with the loop held.
    pub fn shoot(&mut self) -> Result<(), FrameError> {
        let Some(camera) = self.camera_for(crate::camera::View::Front) else {
            return Ok(());
        };
        let (was_view, was_camera, was_flat) = (self.view, self.camera, self.flat_on);
        self.view = crate::camera::View::Front;
        self.camera = camera;
        self.flat_on = false;

        let out = self.render();

        self.view = was_view;
        self.camera = was_camera;
        self.flat_on = was_flat;
        out
    }

    /// Uploads a table and frames the camera on it.
    ///
    /// The framing uses the extent of the **playfield**, not that of everything
    /// in the file: plenty of tables carry stray parts far away —a backglass, a
    /// DMD panel— and framing on all of it leaves the table tiny in a corner.
    pub fn load(&mut self, scene: &vpw_table::geometry::Scene) {
        self.load_with_parts(scene, &[]);
    }

    /// The same, plus the table's moving pieces.
    ///
    /// The caller has to have taken those pieces **out** of `scene` already
    /// (`Scene::remove`), or each one gets drawn twice: once baked at its rest
    /// position and once following the physics. A ghost flipper frozen at its
    /// start angle is one of the more baffling things a player can show.
    pub fn load_with_parts(
        &mut self,
        scene: &vpw_table::geometry::Scene,
        animated: &[vpw_table::animation::AnimatedPart],
    ) {
        let resources = self.upload_static(scene, animated);
        let cache = self.install_table(scene, animated, resources);
        self.install_images(crate::script_images::ScriptImages::new(
            scene.images.iter().map(std::borrow::Cow::Borrowed),
            cache,
        ));
    }

    /// Transfer unused pictures to the script catalog without copying their bytes.
    /// Return the aspect ratio of the artwork available to the floating display.
    pub fn load_game(
        &mut self,
        scene: vpw_table::geometry::Scene,
        animated: &[vpw_table::animation::AnimatedPart],
    ) -> Option<f32> {
        let resources = self.upload_static(&scene, animated);
        self.install_game(UploadedTable { scene, resources }, animated)
    }

    pub fn install_game(
        &mut self,
        uploaded: UploadedTable,
        animated: &[vpw_table::animation::AnimatedPart],
    ) -> Option<f32> {
        let UploadedTable { scene, resources } = uploaded;
        let cache = self.install_table(&scene, animated, resources);
        // A VR cabinet may own the head and have no mesh referencing the HUD glass.
        let key = vpw_table::backglass::BACKGLASS_IMAGE;
        if let Some(gpu_scene) = self.scene.as_mut()
            && !gpu_scene.redrawn.contains_key(key)
            && let Some(image) = scene
                .images
                .iter()
                .find(|image| image.redrawn && image.name == key)
            && let Some((texture, _)) =
                crate::scene::create_image_texture(&self.gpu.device, &self.gpu.queue, image, false)
        {
            gpu_scene.redrawn.insert(key.into(), texture);
        }
        let backglass = self
            .scene
            .as_ref()
            .and_then(|s| s.redrawn.get(vpw_table::backglass::BACKGLASS_IMAGE))
            .cloned()
            .or_else(|| {
                cache
                    .textures
                    .get(vpw_table::backglass::BACKGLASS_IMAGE)
                    .or_else(|| {
                        // VR cabinets own their glass. Reuse the largest glass texture
                        // actually bound to a primitive, including script-driven ones.
                        scene
                            .meshes
                            .iter()
                            .chain(animated.iter().map(|part| &part.mesh))
                            .filter(|mesh| mesh.name.to_ascii_lowercase().contains("backglass"))
                            .filter_map(|mesh| scene.image(&mesh.image))
                            .filter_map(|art| cache.textures.get(&art.name))
                            .max_by_key(|(texture, _)| {
                                u64::from(texture.width()) * u64::from(texture.height())
                            })
                    })
                    .map(|(texture, _)| texture.clone())
            });
        self.install_images(crate::script_images::ScriptImages::new(
            scene.images.into_iter().map(std::borrow::Cow::Owned),
            cache,
        ));
        let texture = backglass?;
        let aspect = texture.width() as f32 / texture.height() as f32;
        let gpu = &self.gpu;
        let painter = self.ui.get_or_insert_with(|| {
            crate::ui::UiRenderer::new(&gpu.device, &gpu.queue, gpu.format())
        });
        painter.bind_image(gpu, vpw_ui::interface::BACKGLASS_IMAGE, texture);
        Some(aspect)
    }

    fn install_images(&mut self, images: crate::script_images::ScriptImages) {
        self.flashers.script_images = images.clone();
        if let Some(dynamic) = &mut self.dynamic {
            dynamic.script_images = images;
        }
    }

    /// The cabinet and HUD share this texture. While a drum moves, upload
    /// only its window, preserving the original row pitch.
    pub fn update_backglass(&self, glass: &crate::direct_b2s::Backglass) {
        let Some(tex) = self
            .scene
            .as_ref()
            .and_then(|s| s.redrawn.get(vpw_table::backglass::BACKGLASS_IMAGE))
        else {
            return;
        };
        let image = glass.image();
        if (tex.width(), tex.height()) != image.dimensions() {
            return;
        }
        for &[x, y, width, height] in glass.dirty() {
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &image.as_raw()[((y * image.width() + x) * 4) as usize
                    ..(((y + height - 1) * image.width() + x + width) * 4) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.width() * 4),
                    rows_per_image: Some(image.height()),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    fn install_table(
        &mut self,
        scene: &vpw_table::geometry::Scene,
        animated: &[vpw_table::animation::AnimatedPart],
        resources: StaticResources,
    ) -> crate::scene::SceneImages {
        self.transmission = Default::default();
        self.reflection_cache.stats = Default::default();
        let StaticResources {
            mut images,
            gpu_scene,
            table_env,
        } = resources;
        // The light the table asked to be seen under, or the shipped map when
        // it asked for none (`Renderer.cpp:208-210`). Per table, not per
        // pipeline: on F-14 it is the only light there is. A copy is kept, so
        // that a player who tries a room and comes back gets the table's own
        // light and not a reload.
        self.table_env = Some(table_env.clone());
        self.pipeline.set_envmap(&self.gpu.device, table_env);
        // The floor's picture, for the ball's planar reflection.
        if let Some(view) = gpu_scene.field_picture.clone() {
            self.pipeline.set_field_picture(&self.gpu.device, view);
        }

        let pf = scene.playfield;
        let head = vpw_table::backbox::Backbox::for_scene(scene);
        self.machine_corners = crate::cabinet::authored_corners(
            pf,
            scene
                .meshes
                .iter()
                .chain(animated.iter().map(|part| &part.mesh)),
        );
        // The sheet itself, flat, and separately the corners of everything
        // standing on it.
        //
        // It used to be one box, the sheet raised by a guessed `0.45 * width`.
        // Two things were wrong with that and they compounded. The guess was
        // nearly twice F-14's real 235; and a box says the tallest thing on the
        // table stands in all four corners of it, which is exactly the claim a
        // camera looking straight down is most expensive to satisfy. Keeping
        // the two apart lets the camera ask where the tall things actually are,
        // and the answer for every table is "not at the edges".
        self.framing = Some((
            vpw_table::geometry::Bounds {
                min: Vec3::new(pf.min.x, pf.min.y, 0.0),
                max: Vec3::new(pf.max.x, pf.max.y, 0.0),
            },
            head,
        ));
        // A generated 3D glass owns the artwork and live score in the
        // machine view. Keep the legacy desktop fallback for custom heads.
        self.backdrop = if scene.built_head {
            None
        } else {
            crate::backdrop_with_images(
                &self.gpu.device,
                &self.gpu.queue,
                &self.pipeline,
                scene,
                &mut images.textures,
            )
        };
        // And the score on it, in the windows the scene worked out. Only with
        // a backdrop: without one the score is on the head.
        self.overlay = self.backdrop.as_ref().map(|_| {
            crate::overlay::ScoreOverlay::new(
                &self.gpu.device,
                &self.gpu.queue,
                &self.pipeline.backdrop_layout,
                &scene.score_windows,
            )
        });
        self.built_head = scene.built_head;
        self.media_panel = None;
        self.head_windows = scene.head_windows.clone();
        self.authored = Some(scene.view);
        self.cabinet = Some(scene.cabinet);
        self.occupied = scene.occupied();
        self.legacy = scene.legacy_bounds();
        self.reframe();
        self.lights
            .upload(&self.gpu.device, &self.gpu.queue, &self.pipeline, scene);
        self.flashers.upload_with_images(
            &self.gpu.device,
            &self.gpu.queue,
            scene,
            &mut images.textures,
        );
        let dynamic = DynamicParts::upload_with_images(
            &self.gpu.device,
            &self.gpu.queue,
            &self.pipeline,
            scene,
            animated,
            (&vpw_table::ball::mesh(), &vpw_table::ball::material()),
            &mut images,
        );
        self.dynamic = Some(dynamic);
        self.scene = Some(gpu_scene);
        self.table_lighting = None;
        self.invalidate_flat();
        images
    }

    pub fn unload(&mut self) {
        self.media_panel = None;
        if let Some(painter) = &mut self.ui {
            painter.release_backglass();
        }
        self.reflection_cache.invalidate();
        self.transmission.target = None;
        self.scene = None;
        self.dynamic = None;
        self.backdrop = None;
        self.overlay = None;
        self.lights.lights.clear();
        self.flashers = Flashers::new(
            &self.gpu.device,
            &self.gpu.queue,
            &self.pipeline.light_frame_layout,
            self.gpu.hdr_format,
            self.gpu.msaa_samples(self.gpu.hdr_format),
        );
    }

    /// The moving pieces, to move them before drawing.
    /// The lamps, to turn on and off as the game does.
    pub fn lights_mut(&mut self) -> &mut crate::lights::Lights {
        &mut self.lights
    }

    /// The flashers, to switch and fade as the script does.
    ///
    /// Handed back with the device and the queue, because setting a flasher
    /// may need both: a script that swaps a picture needs a new bind group,
    /// and everything else is a buffer write.
    pub fn flashers_mut(&mut self) -> (&mut Flashers, &wgpu::Device, &wgpu::Queue) {
        (&mut self.flashers, &self.gpu.device, &self.gpu.queue)
    }

    /// Puts a frame of the machine's dot matrix on the flashers that show it.
    ///
    /// The same frame that goes onto the head through [`Self::set_display`],
    /// by a different route: the head wants a picture with the dots already
    /// drawn, a flasher wants the dots themselves and draws them in its own
    /// shader, the way the original does (`Renderer::SetupDMDRender`,
    /// `Renderer.cpp:1420`). Nothing to do on a table with no such flasher.
    pub fn set_dmd(&mut self, dots: &[u8], width: usize, height: usize) {
        if !self.flashers.shows_dmd() {
            return;
        }
        self.flashers
            .set_dmd(&self.gpu.device, &self.gpu.queue, dots, width, height);
    }

    pub fn set_part_image(&mut self, index: usize, name: &str) {
        if let Some(dynamic) = &mut self.dynamic {
            dynamic.set_part_image(&self.gpu.device, &self.gpu.queue, index, name);
        }
    }

    pub fn dynamic_mut(&mut self) -> Option<&mut DynamicParts> {
        self.dynamic.as_mut()
    }

    /// The queue, which is what writing a matrix needs.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.gpu.queue
    }

    /// How many lit lights the loaded table has.
    pub fn lit_lights(&self) -> usize {
        self.lights.len()
    }

    pub fn stats(&self) -> Option<SceneStats> {
        self.scene.as_ref().map(|s| s.stats)
    }

    pub fn size(&self) -> (u32, u32) {
        self.gpu.size()
    }

    /// Points the renderer at a different canvas, keeping everything else.
    ///
    /// See [`crate::GpuContext::attach`] for why this is needed at all. The
    /// offscreen targets are rebuilt because they are sized to the surface, and
    /// the camera is framed again because the new canvas may be a different
    /// shape; the uploaded table is untouched.
    pub fn attach(
        &mut self,
        target: wgpu::SurfaceTarget<'static>,
        width: u32,
        height: u32,
    ) -> Result<(), crate::GpuInitError> {
        self.gpu.attach(target, width, height)?;
        self.post
            .resize(&self.gpu.device, &self.gpu.queue, width, height);
        self.pipeline.set_probes(
            &self.gpu.device,
            self.post.transmission_view(),
            self.post.sampler(),
            self.post.reflection_view(),
        );
        self.reframe();
        Ok(())
    }

    /// Release a destroyed native window while keeping the loaded table on the GPU.
    pub fn detach_surface(&mut self) {
        self.gpu.surface = None;
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || self.gpu.size() == (width, height) {
            return;
        }
        self.gpu.resize(width, height);
        self.post
            .resize(&self.gpu.device, &self.gpu.queue, width, height);
        self.pipeline.set_probes(
            &self.gpu.device,
            self.post.transmission_view(),
            self.post.sampler(),
            self.post.reflection_view(),
        );
        // A window that changes shape changes what fits, so the view has to be
        // framed again: a table that filled a wide screen leaves the head off
        // the top of a narrow one.
        self.reframe();
    }

    /// Traces the GI groups' lightmaps and hands them to the frame.
    ///
    /// Returns how many groups were baked; zero means the table names no GI
    /// string — or brought its own bake, which is better than ours. See
    /// `crate::bake` for what and why.
    pub fn bake_gi(&mut self, scene: &vpw_table::geometry::Scene) -> usize {
        let groups = crate::bake::gi_groups(scene);
        if groups.is_empty() {
            return 0;
        }
        let bake = crate::bake::bake_gi_set(scene, &groups, crate::bake::INDIRECT_SAMPLES);
        self.apply_gi_bake(
            &bake,
            &groups.iter().map(|g| g.names.clone()).collect::<Vec<_>>(),
        );
        groups.len()
    }

    /// Installs an already-traced bake — this run's, or one a cache kept.
    pub fn apply_gi_bake(&mut self, bake: &crate::bake::GiBakeSet, groups: &[Vec<String>]) {
        let mut data: Vec<u16> = Vec::with_capacity(bake.layers.len() * bake.layers[0].len());
        for layer in &bake.layers {
            data.extend_from_slice(layer);
        }
        // wgpu-hal reads a texture's shape as its intent, and one layer looks
        // like a plain picture to it rather than the array the shader binds.
        // A table whose GI is a single relay gets a spare black layer, and
        // the guess and the binding agree.
        let layers = (bake.layers.len() as u32).max(2);
        data.resize(layers as usize * bake.layers[0].len(), 0);
        let texture = &self.gpu.device.create_texture_with_data(
            &self.gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("vpw-gi-bake"),
                size: wgpu::Extent3d {
                    width: bake.width,
                    height: bake.height,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&data),
        );
        self.pipeline.set_gi_lightmap(
            &self.gpu.device,
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            bake.layers.len() as u32,
        );
        self.lights.set_baked_groups(groups);
        // The lightmap changes what every photograph of the field shows.
        self.invalidate_flat();
    }

    /// Sets the player's day/night, 0 to 1, or clears it with `None`.
    ///
    /// Replaces the table's own global emission scale, exactly as the
    /// original's user mode does — which means dividing the baked factor out
    /// and multiplying the chosen one in, on the three terms the original
    /// scales by it (`Renderer.cpp:1037,1051,1063`): the scene lights, the
    /// ambient, and the environment.
    /// Puts the table in a room of the player's choosing, or back in its own.
    ///
    /// `Some(bytes)` is a Radiance `.hdr` equirectangular map — a real room,
    /// with its dim walls and its few bright lamps kept twenty times apart,
    /// which is what makes the reflections on the steel read as somewhere.
    /// `None` restores the environment the table asked for. Returns whether
    /// the map was accepted; a table that has not loaded yet has nothing to
    /// restore and nothing to light, and says no.
    pub fn set_environment(&mut self, hdr: Option<&[u8]>) -> bool {
        self.invalidate_flat();
        match hdr {
            Some(bytes) => {
                let Some(map) =
                    crate::env::EnvMap::from_hdr(&self.gpu.device, &self.gpu.queue, bytes, "room")
                else {
                    log::warn!("the room's environment map does not decode");
                    return false;
                };
                self.pipeline.set_envmap(&self.gpu.device, map);
                true
            }
            None => match self.table_env.clone() {
                Some(map) => {
                    self.pipeline.set_envmap(&self.gpu.device, map);
                    true
                }
                None => false,
            },
        }
    }

    /// Turns the playfield's reflection probe off and on.
    ///
    /// The probe is a whole second pass over the scene — on a heavy modern
    /// table that is another six hundred thousand triangles a frame — and
    /// vertex work is the one cost that shrinking the render resolution does
    /// not touch. The governor drops it on the low rungs, exactly as the
    /// original's quality settings do (`RenderProbe::REFL_NONE` is a level).
    pub fn set_reflection_enabled(&mut self, on: bool) {
        self.reflection_enabled = on;
    }

    pub fn graphics(&self) -> vpw_ui::graphics::Graphics {
        self.graphics
    }

    pub fn set_graphics(&mut self, options: vpw_ui::graphics::Graphics) {
        if self.graphics == options {
            return;
        }
        self.graphics = options;
        self.reflection_cache.invalidate();
        self.invalidate_flat();
    }

    pub fn set_performance_monitor(&mut self, enabled: bool) {
        self.pipeline.timer = if enabled {
            crate::timing::Timer::new(&self.gpu.device)
        } else {
            None
        };
    }

    pub fn gpu_times(&self) -> Option<crate::GpuTimes> {
        self.pipeline.timer.as_ref()?.latest()
    }

    /// Consume each completed query once without clearing the HUD's last reading.
    pub fn take_gpu_sample(&mut self) -> Option<crate::GpuTimes> {
        self.pipeline.timer.as_mut()?.take_sample()
    }

    pub fn take_reflection_stats(&mut self) -> crate::ReflectionStats {
        std::mem::take(&mut self.reflection_cache.stats)
    }

    pub fn scene_size(&self) -> (u32, u32) {
        self.post.scene_size()
    }
    pub fn samples(&self) -> u32 {
        self.post.depth.texture().sample_count()
    }
    pub fn supports_ambient_occlusion(&self) -> bool {
        self.post.can_sample_depth
    }
    pub fn transient_attachments(&self) -> bool {
        self.post
            .depth
            .texture()
            .usage()
            .contains(wgpu::TextureUsages::TRANSIENT_ATTACHMENT)
    }

    pub fn set_reflection_cache_enabled(&mut self, enabled: bool) {
        self.reflection_cache.set_enabled(enabled);
    }

    /// Renders the scene at a fraction of the surface, the composite
    /// stretching it back. See `Post::set_scale` for why this never blinks.
    pub fn set_render_scale(&mut self, scale: f32) {
        // Only when it really changes. The governor calls this on every rung
        // it steps to, including the first one — which is the reflection
        // probe going off at the *same* resolution — and throwing the flat
        // bake away on a scale that did not move meant a slow bake made the
        // governor step, the step restarted the bake, and the bake never
        // finished.
        if (self.render_scale - scale).abs() < 1e-3 {
            return;
        }
        self.render_scale = scale;
        self.invalidate_flat();
        self.post
            .set_scale(&self.gpu.device, &self.gpu.queue, scale);
        // The probes' views were rebuilt with the targets; the material
        // pipeline holds bind groups onto them and has to be told, exactly
        // as a resize tells it.
        self.pipeline.set_probes(
            &self.gpu.device,
            self.post.transmission_view(),
            self.post.sampler(),
            self.post.reflection_view(),
        );
    }

    pub fn set_table_lighting(&mut self, settings: vpw_table::geometry::LightingSettings) {
        let lighting = settings.resolve();
        self.table_lighting = Some(settings);
        if let Some(scene) = &mut self.scene
            && scene.lighting != lighting
        {
            scene.lighting = lighting;
            self.invalidate_flat();
            self.reflection_cache.invalidate();
        }
    }

    pub fn set_day_night(&mut self, scale: Option<f32>) {
        self.day_night = scale.map(|s| s.clamp(0.0, 1.0));
        self.invalidate_flat();
    }

    /// The table's lighting with the player's day/night applied, if any.
    fn effective_lighting(
        &self,
        lighting: &vpw_table::geometry::Lighting,
    ) -> vpw_table::geometry::Lighting {
        let Some(user) = self.day_night else {
            return *lighting;
        };
        if let Some(mut settings) = self.table_lighting {
            settings.global = user;
            return settings.resolve();
        }
        let factor = user / lighting.global.max(1e-6);
        let mut out = *lighting;
        out.global = user;
        out.emission = out.emission.map(|c| c * factor);
        out.ambient = out.ambient.map(|c| c * factor);
        out.env_scale *= factor;
        out
    }

    /// Reuse the frozen scene and bloom textures when only UI focus changes.
    /// A resize invalidates those textures, so redraw the table once then.
    pub fn present_ui(
        &mut self,
        ui: &vpw_ui::Frame,
        rebuild_scene: bool,
    ) -> Result<bool, FrameError> {
        if rebuild_scene {
            return self.render_frame(Some(ui));
        }
        let Some(frame) = self.gpu.acquire()? else {
            return Ok(false);
        };
        let view = self.gpu.frame_view(&frame);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.post
            .present_timed(&mut encoder, &view, None, self.scene_viewport(Some(ui)));
        self.paint_ui(&mut encoder, &view, ui);
        self.gpu.queue.submit(Some(encoder.finish()));
        self.gpu.present(frame);
        Ok(true)
    }

    pub fn ui_thumbnail(&mut self, key: &str, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
            return false;
        }
        let Ok(mut reader) =
            image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()
        else {
            return false;
        };
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(64 * 1024 * 1024);
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        reader.limits(limits);
        if let Ok(picture) = reader.decode() {
            let thumbnail = if picture.width() <= 960 && picture.height() <= 540 {
                picture.into_rgba8()
            } else {
                picture.thumbnail(960, 540).into_rgba8()
            };
            self.ui_image(
                key,
                thumbnail.width(),
                thumbnail.height(),
                thumbnail.as_raw(),
            );
            return true;
        }
        false
    }

    pub fn ui_image(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]) {
        let gpu = &self.gpu;
        let painter = self.ui.get_or_insert_with(|| {
            crate::ui::UiRenderer::new(&gpu.device, &gpu.queue, gpu.format())
        });
        painter.upload(gpu, key, width, height, pixels);
        if key.starts_with("@pup-panel/")
            && let Some(panel) = &mut self.media_panel
        {
            panel.dirty = true;
        }
    }

    fn paint_ui(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        frame: &vpw_ui::Frame,
    ) {
        let gpu = &self.gpu;
        let painter = self.ui.get_or_insert_with(|| {
            crate::ui::UiRenderer::new(&gpu.device, &gpu.queue, gpu.format())
        });
        painter.draw(&gpu.device, &gpu.queue, encoder, view, frame);
    }

    /// Draws a frame. With no table loaded it only clears, which is still
    /// enough to tell that the chain down to WebGPU is alive.
    pub fn render(&mut self) -> Result<(), FrameError> {
        self.render_frame(None).map(|_| ())
    }

    pub fn present_screen(&mut self, ui: &vpw_ui::Frame) -> Result<bool, FrameError> {
        let Some(frame) = self.gpu.acquire()? else {
            return Ok(false);
        };
        let view = self.gpu.frame_view(&frame);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.paint_ui(&mut encoder, &view, ui);
        self.gpu.queue.submit(Some(encoder.finish()));
        self.gpu.present(frame);
        Ok(true)
    }

    fn scene_viewport(&self, ui: Option<&vpw_ui::Frame>) -> Option<[f32; 4]> {
        let [start, end] = ui?.scene;
        if [start, end] == [0., 1.] {
            return None;
        }
        let (w, h) = self.gpu.size();
        let height = h as f32;
        let y = (start * height).round().clamp(0., height - 1.);
        let bottom = (end * height).round().clamp(y + 1., height);
        Some([0., y, w as f32, bottom - y])
    }

    pub fn render_frame(&mut self, ui: Option<&vpw_ui::Frame>) -> Result<bool, FrameError> {
        // The aspect comes from the surface; the pixel sizes in the frame
        // uniform come from the scene buffers, which the quality ladder may
        // have shrunk — screen-space lookups live in those pixels.
        let (sw, sh) = self.gpu.size();
        let viewport = self.scene_viewport(ui);
        let aspect = sw as f32 / viewport.map_or(sh as f32, |v| v[3]);
        if self
            .backdrop
            .as_ref()
            .is_some_and(|b| b.viewport_aspect != aspect)
        {
            self.layout_backdrop(aspect);
        }
        let (w, h) = self.post.scene_size();

        let Some(scene) = &self.scene else {
            return self.gpu.render().map(|_| true);
        };

        let mut lighting = self.effective_lighting(&scene.lighting);

        // The flat bake, a few photographs a frame, goes first: it writes
        // frame uniforms and lamp levels of its own, and the live
        // `set_frame` below takes the frame back afterwards.
        let head = self.view.draws_backbox() && !self.backdrop_hides_head(self.view);
        let room = matches!(self.view, crate::camera::View::Cabinet);
        if self.flat_on
            && let Some(flat) = &mut self.flat
            && !flat.ready()
        {
            self.reflection_cache.invalidate();
            self.transmission.target = None;
            flat.bake_step(
                &self.gpu.device,
                &self.gpu.queue,
                &self.pipeline,
                &self.post,
                scene,
                &mut self.lights,
                self.camera.view_projection(aspect),
                self.camera.eye(),
                &lighting,
                head,
                room,
                // Always with the playfield's mirror, whatever the governor
                // decided for the live path: the probe's cost is per
                // photograph here, not per frame, and the photographs are
                // what the player will look at for the rest of the session.
                true,
                3,
            );
        }

        // The frame's light lists, before any pass records. In the flat
        // path the bake above may have prepared a forced view; this puts the
        // live levels back.
        // The room's own lamps only when the room is drawn — which is the
        // one view that stands you inside it. See `Mesh::scenery`.
        self.lights
            .prepare(&self.gpu.device, &self.gpu.queue, None, room);
        let options = self.graphics;
        let gi = if options.indirect {
            self.lights.gi_sources(crate::scene::MAX_GI_BULBS)
        } else {
            Default::default()
        };
        let reflections = self.reflection_enabled && options.reflections;
        if !reflections {
            lighting.reflection_strength = -1.0;
        }
        let projection = self.camera.view_projection(aspect);
        self.post.set_occlusion(
            &self.gpu.device,
            &self.gpu.queue,
            if options.occlusion {
                scene.ao_scale
            } else {
                0.0
            },
            projection,
        );
        let mirror = self.pipeline.set_frame(
            &self.gpu.queue,
            projection,
            self.camera.eye(),
            &lighting,
            (w, h),
            &gi,
            scene.field,
            self.dynamic.as_ref().filter(|_| options.shadows),
        );
        let mut post_lighting = scene.lighting;
        if !options.bloom {
            post_lighting.bloom_strength = 0.0;
        }
        post_lighting.exposure *= f32::from(options.exposure) / 100.0;
        use vpw_table::geometry::ToneMapper;
        use vpw_ui::graphics::ToneCurve;
        post_lighting.tone_mapper = match options.tone_curve {
            ToneCurve::Table => post_lighting.tone_mapper,
            ToneCurve::Filmic => ToneMapper::Filmic,
            ToneCurve::AgX => ToneMapper::AgX,
            ToneCurve::Reinhard => ToneMapper::Reinhard,
            ToneCurve::Neutral => ToneMapper::Neutral,
        };
        self.post.set_lighting(&self.gpu.queue, &post_lighting);

        let frame = self.gpu.acquire()?;
        let Some(frame) = frame else { return Ok(false) };

        // Through the sRGB view, not the surface's own format: the shader
        // works in linear light and the hardware does the encode on the way
        // out. See `Gpu::format`.
        let view = self.gpu.frame_view(&frame);
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vpw-frame"),
            });
        if let Some(timer) = &mut self.pipeline.timer {
            timer.begin();
        }
        if head && let (Some(panel), Some(ui)) = (&mut self.media_panel, &self.ui) {
            panel.draw(&self.gpu, ui, &mut encoder);
        }
        let target = self.post.transmission_view();
        let transmission = self.transmission.target.as_ref() != Some(target)
            || self.transmission.projection != projection
            || self.transmission.lamps != self.lights.transmitted_lamps;
        if transmission {
            crate::pass::draw_lights_only(&mut encoder, target, &self.pipeline, &self.lights);
            self.post.blur_transmission(&mut encoder);
            self.transmission.target = Some(target.clone());
            self.transmission.projection = projection;
            self.transmission
                .lamps
                .clone_from(&self.lights.transmitted_lamps);
        } else {
            self.reflection_cache.stats.light_passes_reused += 1;
        }
        let mut reflected = false;
        // Overhead uses the dedicated score dock. Drawing the desktop windows
        // as well would leave a second score underneath the pause button.
        let desktop = self.view == crate::camera::View::Front && self.media_panel.is_none();
        let overlay = self.overlay.as_ref().filter(|_| desktop);
        if let Some(flat) = self.flat.as_ref().filter(|f| self.flat_on && f.ready()) {
            flat.draw(
                &self.gpu.queue,
                &mut encoder,
                &self.post,
                &self.pipeline,
                scene,
                self.dynamic.as_ref(),
                &self.lights,
                Some(&self.flashers),
                head,
                overlay,
            );
        } else {
            // The probe is a whole extra pass over the scene, so it is not drawn
            // for a table that does not mirror. The original skips it the same way,
            // by never creating the probe (`RenderProbe::REFL_NONE`).
            if reflections
                && (scene.lighting.reflection_strength > 0.0 || scene.has_probe_receivers)
            {
                reflected = self.reflection_cache.draw(
                    &mut encoder,
                    &self.post,
                    &self.pipeline,
                    scene,
                    self.dynamic.as_ref(),
                    &self.lights,
                    mirror,
                );
            }
            self.draw_scene(&mut encoder, scene, head, room, desktop);
        }
        self.post.build_bloom(&mut encoder);
        self.post
            .present_timed(&mut encoder, &view, self.pipeline.timer.as_ref(), viewport);
        if let Some(ui) = ui {
            self.paint_ui(&mut encoder, &view, ui);
        }
        if let Some(timer) = &self.pipeline.timer {
            timer.resolve(&mut encoder);
        }
        self.gpu.queue.submit(Some(encoder.finish()));
        if let Some(timer) = &mut self.pipeline.timer {
            timer.submitted(&self.gpu.queue, transmission, reflected);
        }
        self.gpu.present(frame);
        Ok(true)
    }

    /// Replayable once the camera, light lists and probe textures are prepared.
    fn draw_scene(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &GpuScene,
        head: bool,
        room: bool,
        desktop: bool,
    ) {
        let (color, resolve) = self.post.scene_color();
        crate::pass::draw_full(
            encoder,
            color,
            resolve,
            &self.post.depth,
            &self.pipeline,
            scene,
            self.dynamic.as_ref(),
            Some(&self.lights),
            Some(&self.flashers),
            self.backdrop
                .as_ref()
                .filter(|_| desktop)
                .map(|glass| &glass.binding),
            self.overlay.as_ref().filter(|_| desktop),
            move |batch| batch.visible_in(head, room),
        );
    }
}
