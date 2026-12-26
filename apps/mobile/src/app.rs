//! The controller: what the UI's callbacks do, and how news from the map and
//! the server reaches the UI. All of it runs on the UI thread, but for
//! `MapNotice`s and the API call, which post back to it.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mm_api_client::ApiClient;
use mm_domain::{BoundingBox, Coordinate, PlaceId, SavedPlace, TripId};
use mm_map_core::{
    DownloadLimits, Frame, MapConfig, MapEngine, MapNotice, Pinch, Pointer, PointerAction, RegionPlan, RegionProgress,
    SavedRegion,
};
use mm_offline_storage::Storage;
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

use crate::account::AccountState;
use crate::backup::Purpose;
use crate::explore::ExploreState;
use crate::location::LocationState;
use crate::stats::FrameStats;
use crate::{App, Page, PlaceItem, PointerPhase, RegionItem, Strings};

const STYLE_URL: &str = "https://tiles.openfreemap.org/styles/liberty";
/// Names the app to OpenFreeMap, as its terms ask of offline downloads.
pub(crate) const USER_AGENT: &str = concat!("MilesAndMemories/", env!("CARGO_PKG_VERSION"));
pub(crate) const API_URL: &str = env!("MM_API_URL");
/// The deepest level with tiles of its own. The map draws them larger past it.
const DOWNLOAD_ZOOMS: std::ops::RangeInclusive<u8> = 0..=14;

pub(crate) type Failure = Box<dyn std::error::Error>;

thread_local! {
    /// The running app, for news that arrives from other threads and from the
    /// system. The event loop runs one at a time.
    static CONTROLLER: RefCell<Option<Rc<Controller>>> = const { RefCell::new(None) };
}

pub(crate) struct Controller {
    pub(crate) ui: slint::Weak<App>,
    pub(crate) storage: Storage,
    /// The trip on screen.
    pub(crate) trip: Cell<Option<TripId>>,
    pub(crate) data_directory: std::path::PathBuf,
    pub(crate) account: AccountState,
    pub(crate) location: LocationState,
    pub(crate) explore: ExploreState,
    started: Instant,
    map: RefCell<Option<MapEngine>>,
    map_size: Cell<(u32, u32)>,
    foreground: Cell<bool>,
    view: Cell<Option<(BoundingBox, f64)>>,
    plan: RefCell<Option<RegionPlan>>,
    regions: RefCell<Vec<SavedRegion>>,
    pressed_at: Cell<Option<Coordinate>>,
    stats: RefCell<FrameStats>,
    seen_first_frame: Cell<bool>,
    problems: slint::Timer,
    measurement: slint::Timer,
}

pub fn run(data_directory: &Path, started: Instant) -> Result<(), Failure> {
    std::fs::create_dir_all(data_directory)?;
    let storage = Storage::open(&data_directory.join("miles-and-memories.db"))?;
    let ui = App::new()?;
    ui.set_has_location(cfg!(target_os = "android"));
    #[cfg(target_os = "android")]
    ui.global::<crate::Motion>().set_still(crate::android::wants_stillness());
    ui.set_has_backup_files(cfg!(target_os = "android"));
    ui.set_build(build_description().into());
    let strings = ui.global::<Strings>();
    ui.set_startup(strings.invoke_no_measurement());
    ui.set_frames(strings.invoke_no_measurement());
    ui.set_server_configured(!API_URL.is_empty());
    ui.set_server(if API_URL.is_empty() { strings.invoke_no_server() } else { API_URL.into() });

    let controller = Rc::new(Controller {
        ui: ui.as_weak(),
        storage,
        trip: Cell::default(),
        data_directory: data_directory.to_owned(),
        account: AccountState::default(),
        location: LocationState::default(),
        explore: ExploreState::default(),
        started,
        map: RefCell::default(),
        map_size: Cell::default(),
        foreground: Cell::new(true),
        view: Cell::default(),
        plan: RefCell::default(),
        regions: RefCell::default(),
        pressed_at: Cell::default(),
        stats: RefCell::default(),
        seen_first_frame: Cell::default(),
        problems: slint::Timer::default(),
        measurement: slint::Timer::default(),
    });
    controller.refresh_places()?;
    controller.refresh_trips()?;
    connect(&ui, &controller);
    crate::trips::connect(&ui, &controller);
    crate::explore::connect(&ui, &controller);
    CONTROLLER.set(Some(Rc::clone(&controller)));
    controller.use_picked_file();
    crate::account::connect(&ui, &controller);
    tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "ui ready");

    let result = ui.run();
    // The map's thread ends before its cache's directory and the UI go.
    CONTROLLER.take();
    controller.map.take();
    Ok(result?)
}

/// Pauses drawing while the app is in the background.
#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android reports it so far"))]
pub fn set_foreground(foreground: bool) {
    with_controller(|controller| {
        controller.foreground.set(foreground);
        controller.update_visibility();
        controller.update_location(false);
    });
}

#[cfg_attr(not(target_os = "android"), allow(dead_code, reason = "only Android reports it so far"))]
pub fn trim_memory() {
    with_controller(|controller| controller.with_map(MapEngine::trim_memory));
}

pub(crate) fn with_controller(action: impl FnOnce(&Rc<Controller>)) {
    // Clones it out, so that the action may run code that looks it up again.
    if let Some(controller) = CONTROLLER.with_borrow(Clone::clone) {
        action(&controller);
    }
}

/// A closure that holds the controller weakly: the controller outlives
/// the event loop, and a cycle would keep both forever.
macro_rules! on {
    ($held:expr, $controller:ident, || $body:expr) => {{
        let weak = std::rc::Rc::downgrade($held);
        move || {
            if let Some($controller) = weak.upgrade() {
                $body;
            }
        }
    }};
    ($held:expr, $controller:ident, |$($argument:ident),+| $body:expr) => {{
        let weak = std::rc::Rc::downgrade($held);
        move |$($argument),+| {
            if let Some($controller) = weak.upgrade() {
                $body;
            }
        }
    }};
}
pub(crate) use on;

fn connect(ui: &App, controller: &Rc<Controller>) {
    ui.on_page_changed(on!(controller, c, |page| c.page_changed(page)));
    ui.on_map_resized(on!(controller, c, |width, height| c.map_resized(width, height)));
    ui.on_map_pointer(on!(controller, c, |id, phase, x, y| c.with_map(|map| {
        let action = match phase {
            PointerPhase::Down => PointerAction::Down,
            PointerPhase::Move => {
                c.stop_following();
                PointerAction::Move
            }
            PointerPhase::Up => PointerAction::Up,
            PointerPhase::Cancel => PointerAction::Cancel,
        };
        map.pointer(Pointer { id: id.unsigned_abs(), action, x: x.into(), y: y.into() });
    })));
    ui.on_locate(on!(controller, c, || c.locate()));
    ui.on_open_location_settings(on!(controller, c, || c.open_location_settings()));
    ui.on_map_pinch(on!(controller, c, |x, y, dx, dy, scale, degrees| c.with_map(|map| {
        c.stop_following();
        map.pinch(Pinch {
            x: x.into(),
            y: y.into(),
            pan_x: dx.into(),
            pan_y: dy.into(),
            scale: scale.into(),
            degrees: degrees.into(),
        });
    })));
    ui.on_map_pinch_end(on!(controller, c, || c.with_map(MapEngine::pinch_end)));
    ui.on_map_zoom(on!(controller, c, |x, y, levels| c.with_map(|map| map.zoom_by(x.into(), y.into(), levels.into()))));
    ui.on_offline_changed(on!(controller, c, |offline| c.with_map(|map| map.set_offline(offline))));
    ui.on_downloads_opened(on!(controller, c, || c.plan_download()));
    ui.on_download(on!(controller, c, || c.download()));
    ui.on_set_downloading(on!(controller, c, |id, active| c.with_map(|map| map.set_downloading(id.into(), active))));
    ui.on_delete_region(on!(controller, c, |id| c.with_map(|map| map.delete_region(id.into()))));
    ui.on_save_place(on!(controller, c, |name| c.report(c.save_place(&name))));
    ui.on_delete_place(on!(controller, c, |id| c.report(c.delete_place(&id))));
    ui.on_show_place(on!(controller, c, |id| c.report(c.show_place(&id))));
    ui.on_back_up(on!(controller, c, || c.pick_backup(Purpose::Save)));
    ui.on_restore(on!(controller, c, || c.pick_backup(Purpose::Restore)));
    ui.on_check_server(on!(controller, c, || c.check_server()));
    ui.on_measure(on!(controller, c, || c.measure()));
}

impl Controller {
    pub(crate) fn with_ui(&self, action: impl FnOnce(&App)) {
        if let Some(ui) = self.ui.upgrade() {
            action(&ui);
        }
    }

    pub(crate) fn with_map(&self, action: impl FnOnce(&MapEngine)) {
        if let Some(map) = self.map.borrow().as_ref() {
            action(map);
        }
    }

    pub(crate) fn report(&self, result: Result<(), Failure>) {
        if let Err(error) = result {
            self.problem(&error.to_string());
        }
    }

    fn problem(&self, message: &str) {
        tracing::warn!(message, "problem");
        self.with_ui(|ui| ui.set_problem(message.into()));
        let ui = self.ui.clone();
        self.problems.start(slint::TimerMode::SingleShot, Duration::from_secs(6), move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_problem(SharedString::default());
            }
        });
    }

    // MARK: Map

    fn page_changed(&self, page: Page) {
        let mut ask = false;
        if page == Page::Map {
            let first = self.map.borrow().is_none();
            self.report(self.start_map());
            if first {
                ask = self.first_question();
                self.follow_location();
            }
        }
        self.update_visibility();
        self.update_location(ask);
    }

    /// Follows the phone's position while the map is on screen, if allowed.
    fn update_location(&self, ask: bool) {
        if self.on_map() && self.foreground.get() {
            self.ask_for_location(ask);
        } else {
            self.rest_location();
        }
    }

    fn on_map(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.get_page() == Page::Map)
    }

    pub(crate) fn view(&self) -> Option<(BoundingBox, f64)> {
        self.view.get()
    }

    fn update_visibility(&self) {
        self.with_map(|map| map.set_visible(self.on_map() && self.foreground.get()));
    }

    fn map_resized(&self, width: f32, height: f32) {
        let size = (width.round().max(1.0) as u32, height.round().max(1.0) as u32);
        if self.map_size.replace(size) != size {
            let scale = self.scale();
            self.with_map(|map| map.resize(size, scale));
            // The app opens on the map, which can start once it has a size.
            if self.map.borrow().is_none() && self.on_map() {
                self.page_changed(Page::Map);
            }
        }
    }

    fn scale(&self) -> f64 {
        self.ui.upgrade().map_or(1.0, |ui| ui.window().scale_factor().into())
    }

    /// The map starts when it is first looked at, so that it costs the app's
    /// start nothing.
    pub(crate) fn start_map(&self) -> Result<(), Failure> {
        if self.map.borrow().is_some() {
            return Ok(());
        }
        let config = MapConfig {
            style_url: STYLE_URL.into(),
            cache_path: self.data_directory.join("maps.db"),
            limits: DownloadLimits::OPEN_FREE_MAP,
            user_agent: USER_AGENT.into(),
            size: self.map_size.get(),
            scale: self.scale(),
            center: Coordinate::new(20.0, 10.0)?,
            zoom: 1.4,
            offline: self.ui.upgrade().is_some_and(|ui| ui.get_offline()),
        };
        let engine = MapEngine::start(config, |notice| {
            // Pixels become the UI's here, off its thread.
            let news = match notice {
                MapNotice::Frame(frame) => News::frame(&frame),
                other => News::Notice(other),
            };
            let _ = slint::invoke_from_event_loop(move || with_controller(|controller| controller.receive(news)));
        })?;
        engine.show_places(self.storage.places()?);
        self.map.replace(Some(engine));
        Ok(())
    }

    fn receive(&self, news: News) {
        match news {
            News::Frame { pixels, timings } => {
                self.with_ui(|ui| ui.set_map_frame(Image::from_rgba8_premultiplied(pixels)));
                self.stats.borrow_mut().record(Instant::now(), timings);
                self.with_map(MapEngine::frame_shown);
                if !self.seen_first_frame.replace(true) {
                    let elapsed = self.started.elapsed().as_millis();
                    tracing::info!(elapsed_ms = elapsed as u64, "first map frame");
                    self.with_ui(|ui| ui.set_startup(format!("{elapsed} ms").into()));
                }
            }
            News::Notice(MapNotice::Frame(_)) => {}
            News::Notice(MapNotice::LongPress(at)) => {
                self.map_pressed(at);
            }
            News::Notice(MapNotice::Tap(tap)) => self.report(self.map_tapped(tap)),
            News::Notice(MapNotice::Viewport { bounds, zoom }) => {
                self.view.set(Some((bounds, zoom)));
                if self.ui.upgrade().is_some_and(|ui| ui.get_downloads_open()) {
                    self.plan_download();
                }
            }
            News::Notice(MapNotice::Idle) => {
                if let Some(summary) = self.stats.borrow().summary() {
                    tracing::info!(summary, "map idle");
                    self.with_ui(|ui| ui.set_frames(summary.into()));
                }
            }
            News::Notice(MapNotice::Regions(regions)) => {
                let left = regions.len();
                let deleted = self.regions.replace(regions).len() > left;
                self.show_regions();
                if deleted {
                    // The area on screen may be the one that is gone.
                    self.plan_download();
                }
            }
            News::Notice(MapNotice::RegionProgress(progress)) => {
                if let Some(region) = self.regions.borrow_mut().iter_mut().find(|region| region.id == progress.id) {
                    if progress.complete && !region.progress.complete {
                        tracing::info!(resources = progress.completed, bytes = progress.bytes, "region downloaded");
                    }
                    region.progress = progress;
                }
                self.show_regions();
            }
            News::Notice(MapNotice::RegionTooLarge(_)) => {
                self.with_ui(|ui| ui.set_problem(ui.global::<Strings>().invoke_stopped_too_large()));
            }
            News::Notice(MapNotice::Problem(message)) => self.problem(&message),
        }
    }

    // MARK: Offline maps

    fn plan_download(&self) {
        let Some((bounds, _)) = self.view.get() else {
            return;
        };
        let number = next_number(&self.regions.borrow());
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            let name = strings.invoke_region_name(number);
            let plan = RegionPlan::new(&name, bounds, DOWNLOAD_ZOOMS, DownloadLimits::OPEN_FREE_MAP).ok();
            ui.set_estimate(match plan.as_ref().map(|plan| plan.estimate) {
                // Within the provider's limits, both are small numbers.
                Some(estimate) => strings
                    .invoke_estimate(estimate.tiles as i32, estimate.approximate_bytes.div_ceil(1_000_000) as i32),
                None => strings.invoke_too_large(),
            });
            ui.set_can_download(plan.is_some());
            self.plan.replace(plan);
        });
    }

    fn download(&self) {
        if let Some(plan) = self.plan.take() {
            self.with_ui(|ui| ui.set_can_download(false));
            self.with_map(|map| map.download(plan));
        }
    }

    fn show_regions(&self) {
        self.with_ui(|ui| {
            let strings = ui.global::<Strings>();
            let items: Vec<_> = self.regions.borrow().iter().map(|region| region_item(region, &strings)).collect();
            ui.set_regions(ModelRc::new(VecModel::from(items)));
        });
    }

    // MARK: Places

    pub(crate) fn name_place(&self, at: Coordinate) {
        self.pressed_at.set(Some(at));
        self.with_ui(|ui| ui.set_naming(true));
    }

    fn save_place(&self, name: &str) -> Result<(), Failure> {
        let Some(at) = self.pressed_at.get() else {
            return Ok(());
        };
        let place = SavedPlace::new(name, at, now_ms())?;
        self.storage.save_place(&place)?;
        self.with_ui(|ui| ui.set_naming(false));
        self.refresh_places()?;
        self.place_changed(place.id, Some(&place));
        Ok(())
    }

    fn delete_place(&self, id: &str) -> Result<(), Failure> {
        let id: PlaceId = id.parse()?;
        self.storage.delete_place(id)?;
        self.refresh_places()?;
        self.place_changed(id, None);
        Ok(())
    }

    fn show_place(&self, id: &str) -> Result<(), Failure> {
        let id: PlaceId = id.parse()?;
        if let Some(place) = self.storage.places()?.into_iter().find(|place| place.id == id) {
            self.go_to_map()?;
            self.open_saved(place);
        }
        Ok(())
    }

    pub(crate) fn show_on_map(&self, at: Coordinate) -> Result<(), Failure> {
        self.go_to_map()?;
        self.stop_following();
        self.with_map(|map| map.fly_to(at, 13.0));
        Ok(())
    }

    pub(crate) fn refresh_places(&self) -> Result<(), Failure> {
        let places = self.storage.places()?;
        let items: Vec<_> = places
            .iter()
            .map(|place| PlaceItem {
                id: place.id.to_string().into(),
                name: place.name.as_str().into(),
                position: position_text(place.position).into(),
            })
            .collect();
        self.with_ui(|ui| {
            ui.set_storage(ui.global::<Strings>().invoke_place_count(items.len() as i32));
            ui.set_places(ModelRc::new(VecModel::from(items)));
        });
        self.with_map(|map| map.show_places(places));
        Ok(())
    }

    // MARK: Diagnostics

    fn check_server(&self) {
        self.with_ui(|ui| ui.set_server(ui.global::<Strings>().invoke_checking()));
        std::thread::spawn(|| {
            let start = Instant::now();
            let result = ApiClient::new(API_URL).status();
            let elapsed = start.elapsed().as_millis();
            tracing::info!(?result, elapsed_ms = elapsed as u64, "server checked");
            let text = match result {
                Ok(status) => format!("{} {}, {elapsed} ms", status.service, status.version),
                Err(error) => error.to_string(),
            };
            let _ = slint::invoke_from_event_loop(move || {
                with_controller(|controller| controller.with_ui(|ui| ui.set_server(text.into())));
            });
        });
    }

    /// Flies between two cities, which draws every kind of frame there is:
    /// labels, buildings, the whole world and tiles on their way in.
    fn measure(self: &Rc<Self>) {
        let stops = [(48.8584, 2.2945, 14.5), (41.8902, 12.4922, 14.5), (48.8584, 2.2945, 14.5)];
        self.with_ui(|ui| ui.set_page(Page::Map));
        self.stats.replace(FrameStats::default());
        self.report(self.start_map());
        self.stop_following();
        let next = Cell::new(0);
        let weak = Rc::downgrade(self);
        self.measurement.start(slint::TimerMode::Repeated, Duration::from_millis(2500), move || {
            let Some(controller) = weak.upgrade() else { return };
            match stops.get(next.replace(next.get() + 1)) {
                Some(&(latitude, longitude, zoom)) => {
                    if let Ok(at) = Coordinate::new(latitude, longitude) {
                        controller.with_map(|map| map.fly_to(at, zoom));
                    }
                }
                None => {
                    controller.measurement.stop();
                    if let Some(summary) = controller.stats.borrow().summary() {
                        tracing::info!(summary, "measured");
                        controller.with_ui(|ui| ui.set_frames(summary.into()));
                    }
                }
            }
        });
    }
}

enum News {
    Frame { pixels: SharedPixelBuffer<Rgba8Pixel>, timings: mm_map_core::FrameTimings },
    Notice(MapNotice),
}

impl News {
    fn frame(frame: &Frame) -> Self {
        let pixels = SharedPixelBuffer::clone_from_slice(&frame.pixels, frame.width, frame.height);
        Self::Frame { pixels, timings: frame.timings }
    }
}

fn region_item(region: &SavedRegion, strings: &Strings<'_>) -> RegionItem {
    let RegionProgress { active, complete, completed, required, required_is_known, bytes, .. } = region.progress;
    let megabytes = format!("{:.1}", bytes as f64 / 1_000_000.0).into();
    RegionItem {
        id: i32::try_from(region.id).unwrap_or(i32::MAX),
        name: region.name.as_str().into(),
        status: match (complete, active) {
            (true, _) => strings.invoke_region_ready(megabytes),
            (false, true) => strings.invoke_region_downloading(megabytes),
            (false, false) => strings.invoke_region_paused(megabytes),
        },
        // Until the total is known, any share would jump back later.
        progress: if required_is_known && required > 0 { completed as f32 / required as f32 } else { 0.0 },
        active,
        complete,
    }
}

pub(crate) fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// A number for the next region that no other has. Phase 2 names regions after
/// the place that they show.
fn next_number(regions: &[SavedRegion]) -> i32 {
    let last = regions.iter().map(|region| region.id).max().unwrap_or(0);
    i32::try_from(last).unwrap_or(0) + 1
}

pub(crate) fn position_text(at: Coordinate) -> String {
    let side = |value: f64, positive: char, negative: char| if value < 0.0 { negative } else { positive };
    let (latitude, longitude) = (at.latitude(), at.longitude());
    format!(
        "{:.4}° {}, {:.4}° {}",
        latitude.abs(),
        side(latitude, 'N', 'S'),
        longitude.abs(),
        side(longitude, 'E', 'W')
    )
}

fn build_description() -> String {
    // Checks that a small build leaves out, such as for overflow.
    let checked = if cfg!(debug_assertions) { ", checked" } else { "" };
    format!("{} ({}) {}{checked}", env!("CARGO_PKG_VERSION"), env!("MM_BUILD_NUMBER"), env!("MM_GIT_SHA"))
}
