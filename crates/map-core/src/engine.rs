//! The thread that owns the map.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mln_rs::mln_engine::camera::{AnimationOptions, CameraOptions, CameraUpdate, CameraUpdateMode};
use mln_rs::mln_engine::geo::ScreenCoordinate;
use mln_rs::mln_engine::gestures::{
    DragAction, GestureEvent, GestureRecognizer, Input, NextTick, PointerFlags, PointerKind,
};
use mln_rs::mln_engine::map::MapEvent;
use mln_rs::mln_engine::storage::offline::{
    OfflineRegionDefinition, OfflineRegionDownloadState, OfflineRegionObserver, OfflineRegionStatus,
    OfflineTilePyramidRegionDefinition,
};
use mln_rs::mln_style::geo::{LatLng, LatLngBounds, WrapMode};
use mln_rs::mln_style::size::Size;
use mln_rs::{
    BuiltinSourcesExt, Context, ContextOptions, DemandMode, FrameDisposition, GeoJsonSourceOptions, LogicalExtent, Map,
    MapOptions, MapTarget, NetworkMode, parse_geojson, set_network_mode,
};
use mm_domain::{BoundingBox, Coordinate, SavedPlace};

use crate::region::{DownloadLimits, RegionPlan, RegionProgress, SavedRegion};

const PLACES: &str = "mm-places";

pub struct MapConfig {
    pub style_url: String,
    /// Where tiles are kept: what the map showed lately, and offline regions.
    pub cache_path: PathBuf,
    pub user_agent: String,
    /// What the tile provider lets one download take.
    pub limits: DownloadLimits,
    /// In logical pixels.
    pub size: (u32, u32),
    /// Device pixels per logical pixel.
    pub scale: f64,
    pub center: Coordinate,
    pub zoom: f64,
    /// Starts without the network.
    pub offline: bool,
}

/// One drawn frame: premultiplied RGBA, top row first.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub timings: FrameTimings,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameTimings {
    pub draw: Duration,
    /// Copying the frame from the GPU, which sharing a texture would save
    /// (docs/adr/0004-map-embedding.md).
    pub readback: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerAction {
    Down,
    Move,
    Up,
    Cancel,
}

/// A finger or the mouse, in logical pixels from the map's top left corner.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub id: u32,
    pub action: PointerAction,
    pub x: f64,
    pub y: f64,
}

/// One step of a two-finger gesture that the UI framework recognized. Values
/// are changes since the last step.
#[derive(Clone, Copy, Debug)]
pub struct Pinch {
    /// Between the fingers, in logical pixels.
    pub x: f64,
    pub y: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    /// 1 leaves the zoom alone.
    pub scale: f64,
    /// How far the fingers turned clockwise.
    pub degrees: f64,
}

/// What the map tells the app, from a thread of the map's.
pub enum MapNotice {
    /// A new frame. The next one waits for [`MapEngine::frame_shown`].
    Frame(Frame),
    LongPress(Coordinate),
    /// The visible area, after the map moved.
    Viewport {
        bounds: BoundingBox,
        zoom: f64,
    },
    /// The map drew everything it shows, and rests.
    Idle,
    Regions(Vec<SavedRegion>),
    RegionProgress(RegionProgress),
    /// A download reached the provider's limit, and stopped.
    RegionTooLarge(i64),
    /// Something failed that the app should tell the user about. The map goes on.
    Problem(String),
}

type Notify = Arc<dyn Fn(MapNotice) + Send + Sync>;

enum Command {
    Wake,
    FrameShown,
    Visible(bool),
    Pointer(Pointer, Instant),
    Pinch(Pinch),
    PinchEnd,
    Zoom { x: f64, y: f64, levels: f64 },
    Resize { size: (u32, u32), scale: f64 },
    FlyTo(Coordinate, f64),
    Places(Vec<SavedPlace>),
    Offline(bool),
    Download(RegionPlan),
    SetDownloading(i64, bool),
    StopTooLarge(i64),
    DeleteRegion(i64),
    TrimMemory,
    Stop,
}

/// The handle to the map's thread. Dropping it stops the thread.
pub struct MapEngine {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl MapEngine {
    pub fn start(config: MapConfig, notify: impl Fn(MapNotice) + Send + Sync + 'static) -> std::io::Result<Self> {
        let (commands, inbox) = mpsc::channel();
        let waker = commands.clone();
        let notify: Notify = Arc::new(notify);
        let thread = std::thread::Builder::new().name("map".into()).spawn(move || {
            let result = Worker::new(config, waker, Arc::clone(&notify)).map(|worker| worker.run(&inbox));
            if let Err(error) = result {
                notify(MapNotice::Problem(error.to_string()));
            }
        })?;
        Ok(Self { commands, thread: Some(thread) })
    }

    fn send(&self, command: Command) {
        // Fails only after the thread stopped, which has told the app why.
        let _ = self.commands.send(command);
    }

    /// Lets the map draw its next frame.
    pub fn frame_shown(&self) {
        self.send(Command::FrameShown);
    }

    /// A hidden map draws nothing. Downloads go on.
    pub fn set_visible(&self, visible: bool) {
        self.send(Command::Visible(visible));
    }

    pub fn pointer(&self, pointer: Pointer) {
        self.send(Command::Pointer(pointer, Instant::now()));
    }

    pub fn pinch(&self, step: Pinch) {
        self.send(Command::Pinch(step));
    }

    pub fn pinch_end(&self) {
        self.send(Command::PinchEnd);
    }

    /// Zooms around a point, as a mouse wheel or a button does.
    pub fn zoom_by(&self, x: f64, y: f64, levels: f64) {
        self.send(Command::Zoom { x, y, levels });
    }

    pub fn resize(&self, size: (u32, u32), scale: f64) {
        self.send(Command::Resize { size, scale });
    }

    pub fn fly_to(&self, center: Coordinate, zoom: f64) {
        self.send(Command::FlyTo(center, zoom));
    }

    pub fn show_places(&self, places: Vec<SavedPlace>) {
        self.send(Command::Places(places));
    }

    /// Stops or resumes the map's use of the network.
    pub fn set_offline(&self, offline: bool) {
        self.send(Command::Offline(offline));
    }

    pub fn download(&self, plan: RegionPlan) {
        self.send(Command::Download(plan));
    }

    /// Pauses or resumes a download, which goes on from where it stopped.
    pub fn set_downloading(&self, region: i64, downloading: bool) {
        self.send(Command::SetDownloading(region, downloading));
    }

    /// Cancels a download or deletes a finished one, and frees its space.
    pub fn delete_region(&self, region: i64) {
        self.send(Command::DeleteRegion(region));
    }

    pub fn trim_memory(&self) {
        self.send(Command::TrimMemory);
    }
}

impl Drop for MapEngine {
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

struct Worker {
    context: Context,
    commands: Sender<Command>,
    limits: DownloadLimits,
    recognizer: GestureRecognizer<Map>,
    notify: Notify,
    style_url: String,
    started: Instant,
    places: Vec<SavedPlace>,
    style_loaded: bool,
    visible: bool,
    /// The app is still showing the last frame.
    frame_pending: bool,
    viewport_dirty: bool,
}

impl Worker {
    fn new(config: MapConfig, waker: Sender<Command>, notify: Notify) -> Result<Self, Failure> {
        set_network_mode(if config.offline { NetworkMode::Offline } else { NetworkMode::Automatic });
        let context = mln_rs::context(&ContextOptions {
            cache_path: Some(config.cache_path),
            user_agent: Some(config.user_agent),
            ..Default::default()
        })?;
        let commands = waker.clone();
        let size = Size::new(config.size.0, config.size.1);
        let mut map = context.create_map(MapOptions { size, scale_factor: config.scale, ..Default::default() })?;
        map.set_waker(Some(Arc::new(move || {
            let _ = waker.send(Command::Wake);
        })));
        map.set_target(MapTarget::Offscreen { size, device: None })?;
        map.jump_to(&CameraOptions {
            center: Some(lat_lng(config.center)?),
            zoom: Some(config.zoom),
            ..Default::default()
        });
        map.load_style_url(&config.style_url);
        let worker = Self {
            context,
            commands,
            limits: config.limits,
            recognizer: GestureRecognizer::new(map),
            notify,
            style_url: config.style_url,
            started: Instant::now(),
            places: Vec::new(),
            style_loaded: false,
            visible: true,
            frame_pending: false,
            viewport_dirty: true,
        };
        worker.report_regions()?;
        Ok(worker)
    }

    fn run(mut self, inbox: &Receiver<Command>) {
        loop {
            let first = match self.wait() {
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(limit) => inbox.recv_timeout(limit),
            };
            match first {
                Ok(command) => {
                    // Take all that waits, so that a burst of moves costs one frame.
                    for command in std::iter::once(command).chain(inbox.try_iter()) {
                        if matches!(command, Command::Stop) {
                            return;
                        }
                        if let Err(error) = self.handle(command) {
                            self.problem(&error.to_string());
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.recognizer.tick(self.millis(Instant::now()));
            self.report_gestures();
            if self.visible && !self.frame_pending {
                self.draw();
            }
            self.report_events();
        }
    }

    /// How long nothing has to happen, or `None` until a command comes.
    fn wait(&self) -> Option<Duration> {
        let now = Instant::now();
        let tick = self.recognizer.next_tick().map(|next| match next {
            NextTick::Frame => Duration::from_millis(8),
            NextTick::At(at) => Duration::from_secs_f64((at - self.millis(now)).max(0.0) / 1000.0),
        });
        let map = self.recognizer.camera();
        let frame = if !self.visible || self.frame_pending {
            None
        } else if map.has_pending_update() {
            Some(Duration::ZERO)
        } else {
            map.repaint_at().map(|at| at.saturating_duration_since(now))
        };
        [tick, frame].into_iter().flatten().min()
    }

    fn millis(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.started).as_secs_f64() * 1000.0
    }

    fn problem(&self, message: &str) {
        tracing::warn!(message, "map problem");
        (self.notify)(MapNotice::Problem(message.to_owned()));
    }

    fn handle(&mut self, command: Command) -> Result<(), Failure> {
        match command {
            Command::Wake | Command::Stop => {}
            Command::FrameShown => self.frame_pending = false,
            Command::Visible(visible) => {
                self.visible = visible;
                if visible {
                    self.recognizer.camera_mut().trigger_repaint();
                }
            }
            Command::Pointer(pointer, at) => self.pointer(pointer, at),
            Command::Pinch(step) => {
                let pan = ScreenCoordinate::new(step.pan_x, step.pan_y);
                self.delta(step.x, step.y, false, pan, step.scale.log2(), -step.degrees);
            }
            Command::PinchEnd => {
                self.recognizer.handle(Input::DeltaEnd { fling: None }, self.millis(Instant::now()));
            }
            Command::Zoom { x, y, levels } => self.delta(x, y, true, ScreenCoordinate::default(), levels, 0.0),
            Command::Resize { size, scale } => {
                let extent = LogicalExtent::new(Size::new(size.0, size.1), scale);
                self.recognizer.camera_mut().resize(extent)?;
                self.viewport_dirty = true;
            }
            Command::FlyTo(center, zoom) => {
                self.recognizer.camera_mut().update_camera(&CameraUpdate {
                    mode: CameraUpdateMode::Fly,
                    camera: CameraOptions { center: Some(lat_lng(center)?), zoom: Some(zoom), ..Default::default() },
                    animation: AnimationOptions { duration: Some(Duration::from_millis(1200)), ..Default::default() },
                    ..Default::default()
                });
            }
            Command::Places(places) => {
                self.places = places;
                self.draw_places()?;
            }
            Command::Offline(offline) => {
                set_network_mode(if offline { NetworkMode::Offline } else { NetworkMode::Automatic });
            }
            Command::Download(plan) => {
                let definition = OfflineRegionDefinition::from(OfflineTilePyramidRegionDefinition::new(
                    self.style_url.clone(),
                    LatLngBounds::hull(lat_lng(plan.bounds.south_west)?, eastern_corner(plan.bounds)?),
                    f64::from(*plan.zooms.start()),
                    f64::from(*plan.zooms.end()),
                    self.recognizer.camera().scale_factor() as f32,
                    false,
                )?);
                let region = self.context.offline()?.create_region(&definition, &plan.name.into_bytes())?;
                self.set_downloading(region.id, true)?;
                self.report_regions()?;
            }
            Command::SetDownloading(id, downloading) => {
                self.set_downloading(id, downloading)?;
                self.report_regions()?;
            }
            Command::StopTooLarge(id) => {
                self.set_downloading(id, false)?;
                self.report_regions()?;
                (self.notify)(MapNotice::RegionTooLarge(id));
            }
            Command::DeleteRegion(id) => {
                self.context.offline()?.delete_region(id)?;
                self.report_regions()?;
            }
            Command::TrimMemory => self.recognizer.camera_mut().reduce_memory_use(),
        }
        Ok(())
    }

    fn delta(&mut self, x: f64, y: f64, discrete: bool, pan: ScreenCoordinate, zoom: f64, bearing: f64) {
        let anchor = Some(ScreenCoordinate::new(x, y));
        let input = Input::Delta { anchor, discrete, pan, zoom, bearing, pitch: 0.0 };
        self.recognizer.handle(input, self.millis(Instant::now()));
    }

    fn pointer(&mut self, pointer: Pointer, at: Instant) {
        let Pointer { id, action, x, y } = pointer;
        let position = ScreenCoordinate::new(x, y);
        let input = match action {
            PointerAction::Down => Input::PointerDown {
                id,
                kind: PointerKind::Touch,
                position,
                drag_action: DragAction::Pan,
                flags: PointerFlags::for_kind(PointerKind::Touch),
            },
            PointerAction::Move => Input::PointerMove { id, position },
            PointerAction::Up => Input::PointerUp { id, position },
            PointerAction::Cancel => Input::PointerCancel { id },
        };
        self.recognizer.handle(input, self.millis(at));
    }

    fn draw(&mut self) {
        let map = self.recognizer.camera_mut();
        let start = Instant::now();
        match map.render(DemandMode::IfChanged) {
            Ok(result) if result.disposition == FrameDisposition::Rendered => {}
            Ok(_) => return,
            Err(error) => return self.problem(&error.to_string()),
        }
        let drawn = Instant::now();
        match map.read_pixels() {
            Ok(image) => {
                self.frame_pending = true;
                let timings = FrameTimings { draw: drawn - start, readback: drawn.elapsed() };
                let Size { width, height } = image.size;
                (self.notify)(MapNotice::Frame(Frame { width, height, pixels: image.data, timings }));
            }
            Err(error) => self.problem(&error.to_string()),
        }
    }

    fn report_gestures(&mut self) {
        for event in self.recognizer.take_events() {
            if let GestureEvent::LongPress { position, .. } = event
                && let Ok(at) = self.recognizer.camera().lat_lng_for_pixel(&position, WrapMode::Wrapped)
                && let Ok(at) = Coordinate::new(at.latitude(), at.longitude())
            {
                (self.notify)(MapNotice::LongPress(at));
            }
        }
    }

    fn report_events(&mut self) {
        for event in self.recognizer.camera_mut().drain_events() {
            match event {
                MapEvent::StyleLoaded => {
                    self.style_loaded = true;
                    if let Err(error) = self.draw_places() {
                        self.problem(&error.to_string());
                    }
                }
                MapEvent::CameraDidChange(_) | MapEvent::CameraIsChanging(_) => self.viewport_dirty = true,
                MapEvent::Idle => (self.notify)(MapNotice::Idle),
                MapEvent::LoadingFailed(error) => self.problem(&error.to_string()),
                MapEvent::RenderError(error) => self.problem(&error.to_string()),
                _ => {}
            }
        }
        if self.viewport_dirty && !self.recognizer.pointer_gesture_active() {
            self.viewport_dirty = false;
            let map = self.recognizer.camera();
            let camera = map.camera();
            let options = CameraOptions { center: Some(camera.center), zoom: Some(camera.zoom), ..Default::default() };
            let bounds = map.lat_lng_bounds_for_camera(&options).map_err(Failure::from).and_then(|bounds| {
                let corner = |at: LatLng| Coordinate::new(at.latitude(), at.longitude());
                Ok(BoundingBox::new(corner(bounds.southwest())?, corner(bounds.northeast())?)?)
            });
            if let Ok(bounds) = bounds {
                (self.notify)(MapNotice::Viewport { bounds, zoom: camera.zoom });
            }
        }
    }

    /// Draws the saved places over the style, whose own layers they need.
    fn draw_places(&mut self) -> Result<(), Failure> {
        if !self.style_loaded {
            return Ok(());
        }
        let features: Vec<_> = self
            .places
            .iter()
            .map(|place| {
                serde_json::json!({
                    "type": "Feature",
                    "geometry": {
                        "type": "Point",
                        "coordinates": [place.position.longitude(), place.position.latitude()],
                    },
                    "properties": { "name": place.name },
                })
            })
            .collect();
        let data = serde_json::json!({ "type": "FeatureCollection", "features": features }).to_string();
        let data = parse_geojson(&data)?;
        let map = self.recognizer.camera_mut();
        if map.source(PLACES).is_some() {
            map.set_geojson_source_data(PLACES, data)?;
            return Ok(());
        }
        map.add_geojson_source(PLACES, data, &GeoJsonSourceOptions::default())?;
        let circle = serde_json::json!({
            "id": "mm-places-dot", "type": "circle", "source": PLACES,
            "paint": {
                "circle-radius": 9, "circle-color": "#E4572E",
                "circle-stroke-width": 3, "circle-stroke-color": "#FFFFFF",
            },
        });
        map.add_style_layer_json(&circle.to_string(), None)?;
        Ok(())
    }

    fn set_downloading(&self, id: i64, downloading: bool) -> Result<(), Failure> {
        let state = if downloading { OfflineRegionDownloadState::Active } else { OfflineRegionDownloadState::Inactive };
        let observer = Box::new(Observer {
            id,
            notify: Arc::clone(&self.notify),
            commands: self.commands.clone(),
            max_bytes: self.limits.max_bytes,
        });
        self.context.offline()?.update_region(id, None, Some(observer), Some(state))?;
        Ok(())
    }

    fn report_regions(&self) -> Result<(), Failure> {
        let offline = self.context.offline()?;
        let mut regions = Vec::new();
        for region in offline.regions()? {
            regions.push(SavedRegion {
                id: region.id,
                name: String::from_utf8_lossy(&region.metadata).into_owned(),
                progress: progress(region.id, offline.region_status(region.id)?),
            });
        }
        (self.notify)(MapNotice::Regions(regions));
        Ok(())
    }
}

/// Reports a download from the cache database's thread.
struct Observer {
    id: i64,
    notify: Notify,
    commands: Sender<Command>,
    max_bytes: u64,
}

impl OfflineRegionObserver for Observer {
    fn status_changed(&self, status: OfflineRegionStatus) {
        let progress = progress(self.id, status);
        if progress.active && !progress.complete && progress.bytes > self.max_bytes {
            let _ = self.commands.send(Command::StopTooLarge(self.id));
        }
        (self.notify)(MapNotice::RegionProgress(progress));
    }

    fn response_error(&self, error: mln_rs::mln_engine::storage::response::ResourceError) {
        // The engine tries again by itself, so this is no problem of the user's.
        tracing::warn!(region = self.id, ?error, "an offline resource failed");
    }
}

fn progress(id: i64, status: OfflineRegionStatus) -> RegionProgress {
    RegionProgress {
        id,
        active: status.download_state == OfflineRegionDownloadState::Active,
        // An untouched region requires nothing yet, and so isn't done.
        complete: status.required_resource_count_is_precise && status.complete(),
        completed: status.completed_resource_count,
        required: status.required_resource_count,
        required_is_known: status.required_resource_count_is_precise,
        bytes: status.completed_resource_size,
    }
}

fn lat_lng(at: Coordinate) -> Result<LatLng, Failure> {
    Ok(LatLng::new(at.latitude(), at.longitude())?)
}

/// The north-east corner, past 180° for an area across the antimeridian, so
/// that the engine doesn't take the long way round.
fn eastern_corner(bounds: BoundingBox) -> Result<LatLng, Failure> {
    let turn = if bounds.crosses_antimeridian() { 360.0 } else { 0.0 };
    Ok(LatLng::new(bounds.north_east.latitude(), bounds.north_east.longitude() + turn)?)
}
