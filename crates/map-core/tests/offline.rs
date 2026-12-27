//! Downloads a region from a server of the test's own, stops the server, and
//! draws the region from the device alone.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "a test fails by panicking")]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mm_domain::{BoundingBox, Coordinate};
use mm_map_core::{
    DownloadLimits, DrawnRoute, Follow, Frame, Ground, Location, MapConfig, MapEngine, MapNotice, MapStyle, Margins,
    Marker, MarkerImage, Pointer, PointerAction, RegionPlan, TileSource,
};

const TILE_COLOR: [u8; 4] = [15, 76, 92, 255];
const ROUTE_COLOR: [u8; 4] = [216, 31, 38, 255];
const MARKER_COLOR: [u8; 4] = [20, 128, 61, 255];
const LOCATION_COLOR: [u8; 4] = [37, 99, 235, 255];
/// A picture from above.
const PICTURE_COLOR: [u8; 4] = [30, 90, 40, 255];
/// The style's background, which shows where there is no tile.
const EMPTY_COLOR: [u8; 4] = [255, 0, 255, 255];

struct TileServer {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    tiles: Arc<AtomicUsize>,
}

impl TileServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (stopped, tiles) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let server = Self { address, stopped: Arc::clone(&stopped), tiles: Arc::clone(&tiles) };
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let (mut stream, tiles) = (stream.unwrap(), Arc::clone(&tiles));
                std::thread::spawn(move || {
                    let mut request = [0; 4096];
                    let length = stream.read(&mut request).unwrap_or(0);
                    let path = String::from_utf8_lossy(&request[..length]).split(' ').nth(1).unwrap_or("").to_owned();
                    let (kind, body) = if path == "/style.json" {
                        ("application/json", style(address))
                    } else if path.starts_with("/picture/") {
                        ("image/png", tile(PICTURE_COLOR))
                    } else {
                        tiles.fetch_add(1, Ordering::SeqCst);
                        ("image/png", tile(TILE_COLOR))
                    };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncache-control: max-age=86400\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
                });
            }
        });
        server
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        // The listener notices with its next connection.
        let _ = std::net::TcpStream::connect(self.address);
    }

    fn style_url(&self) -> String {
        format!("http://{}/style.json", self.address)
    }
}

fn style(address: SocketAddr) -> Vec<u8> {
    let [r, g, b, _] = EMPTY_COLOR;
    format!(
        r#"{{"version":8,
            "sources":{{"tiles":{{"type":"raster","tileSize":256,"maxzoom":14,"tiles":["http://{address}/{{z}}/{{x}}/{{y}}.png"]}}}},
            "layers":[
                {{"id":"empty","type":"background","paint":{{"background-color":"rgb({r},{g},{b})"}}}},
                {{"id":"tiles","type":"raster","source":"tiles","paint":{{"raster-fade-duration":0}}}}]}}"#
    )
    .into_bytes()
}

fn tile(color: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 256, 256);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&color.repeat(256 * 256)).unwrap();
    writer.finish().unwrap();
    bytes
}

fn at(latitude: f64, longitude: f64) -> Coordinate {
    Coordinate::new(latitude, longitude).unwrap()
}

fn start(
    style_url: String,
    cache: &Path,
    center: Coordinate,
    offline: bool,
    limits: DownloadLimits,
) -> (MapEngine, Receiver<MapNotice>) {
    let (sender, notices) = mpsc::channel();
    let config = MapConfig {
        style: MapStyle::drawn(&style_url),
        base_style_url: style_url,
        cache_path: cache.to_owned(),
        user_agent: "mm-test".into(),
        limits,
        size: (256, 256),
        scale: 1.0,
        center,
        zoom: 12.0,
        offline,
    };
    let engine = MapEngine::start(config, move |notice| {
        let _ = sender.send(notice);
    });
    (engine.unwrap(), notices)
}

/// Shows frames until `done` says so.
fn wait_for(engine: &MapEngine, notices: &Receiver<MapNotice>, mut done: impl FnMut(&MapNotice) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let notice = notices.recv_timeout(left).expect("the map should get there within 30 seconds");
        if matches!(notice, MapNotice::Frame(_)) {
            engine.frame_shown();
        }
        if done(&notice) {
            return;
        }
    }
}

fn center_pixel(frame: &Frame) -> [u8; 4] {
    let middle = (frame.height / 2 * frame.width + frame.width / 2) as usize * 4;
    frame.pixels[middle..middle + 4].try_into().unwrap()
}

/// One test, because the engine's network switch is the process's.
#[test]
fn a_downloaded_region_draws_without_a_network() {
    let directory = tempfile::tempdir().unwrap();
    let cache = directory.path().join("maps.db");
    let server = TileServer::start();
    let (inside, elsewhere) = (at(17.385, 78.486), at(-33.86, 151.21));

    // Looking elsewhere, so that no tile of the region is there by chance.
    let bounds = BoundingBox::new(at(17.33, 78.43), at(17.44, 78.54)).unwrap();
    let plan = RegionPlan::new("Hyderabad", bounds, 10..=13, DownloadLimits::OPEN_FREE_MAP).unwrap();
    {
        // The provider's limit holds whatever the estimate said.
        let limits = DownloadLimits { max_bytes: 100, ..DownloadLimits::OPEN_FREE_MAP };
        let (engine, notices) =
            start(server.style_url(), &directory.path().join("limited.db"), elsewhere, false, limits);
        engine.download(plan.clone());
        wait_for(&engine, &notices, |notice| matches!(notice, MapNotice::RegionTooLarge(_)));
    }
    {
        let (engine, notices) = start(server.style_url(), &cache, elsewhere, false, DownloadLimits::OPEN_FREE_MAP);
        engine.download(plan);
        let mut downloaded = 0;
        wait_for(&engine, &notices, |notice| match notice {
            MapNotice::RegionProgress(progress) if progress.complete => {
                downloaded = progress.completed;
                true
            }
            MapNotice::Problem(problem) => panic!("{problem}"),
            _ => false,
        });
        assert!(downloaded > 5, "the style and its tiles, not {downloaded}");
    }

    {
        // Another ground, with what the app drew still on it, and back.
        let (engine, notices) = start(
            server.style_url(),
            &directory.path().join("ground.db"),
            inside,
            false,
            DownloadLimits::OPEN_FREE_MAP,
        );
        let shows = |color| {
            wait_for(
                &engine,
                &notices,
                |notice| matches!(notice, MapNotice::Frame(frame) if center_pixel(frame) == color),
            );
        };
        shows(TILE_COLOR);
        let url = format!("http://{}/picture/{{z}}/{{x}}/{{y}}.png", server.address);
        let pictures = Ground::Pictures(TileSource { url, deepest: 15 });
        engine.set_style(MapStyle { url: server.style_url(), ground: pictures });
        shows(PICTURE_COLOR);
        engine.show_location(Some(Location { at: inside, accuracy: 0.0, heading: None }));
        shows(LOCATION_COLOR);
        engine.set_style(MapStyle::drawn(&server.style_url()));
        engine.show_location(None);
        shows(TILE_COLOR);
        // One that can't be loaded: the old one comes back, and can be drawn on.
        engine.set_style(MapStyle::drawn("http://127.0.0.1:1/none.json"));
        engine.set_offline(true);
        wait_for(&engine, &notices, |notice| matches!(notice, MapNotice::StyleFailed));
        engine.show_location(Some(Location { at: inside, accuracy: 0.0, heading: None }));
        shows(LOCATION_COLOR);
        engine.set_offline(false);
    }

    server.stop();
    let requested = server.tiles.load(Ordering::SeqCst);

    // A new engine, as after a restart of the app, that knows the region.
    let color_at = |center| {
        let (engine, notices) = start(server.style_url(), &cache, center, true, DownloadLimits::OPEN_FREE_MAP);
        let (mut color, mut names, mut idle) = (None, Vec::new(), false);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !idle && Instant::now() < deadline {
            match notices.recv_timeout(Duration::from_millis(500)) {
                Ok(MapNotice::Frame(frame)) => {
                    color = Some(center_pixel(&frame));
                    engine.frame_shown();
                }
                Ok(MapNotice::Regions(regions)) => names = regions.into_iter().map(|region| region.name).collect(),
                Ok(MapNotice::Idle) => idle = true,
                _ => {}
            }
        }
        assert_eq!(names, ["Hyderabad"]);
        color
    };
    assert_eq!(color_at(inside), Some(TILE_COLOR), "the region draws its tiles");
    // The test's own check: without a download there is nothing to draw.
    assert_eq!(color_at(at(48.85, 2.35)), Some(EMPTY_COLOR), "Paris was never downloaded");
    assert_eq!(server.tiles.load(Ordering::SeqCst), requested, "nothing asked the network");

    // The phone's own position, over the tiles and off again.
    let (engine, notices) = start(server.style_url(), &cache, inside, true, DownloadLimits::OPEN_FREE_MAP);
    let shows = |color| {
        wait_for(&engine, &notices, |notice| matches!(notice, MapNotice::Frame(frame) if center_pixel(frame) == color));
    };
    shows(TILE_COLOR);
    engine.show_location(Some(Location { at: inside, accuracy: 30.0, heading: None }));
    shows(LOCATION_COLOR);
    engine.show_location(None);
    shows(TILE_COLOR);

    // The map turns with someone who goes east, and back with a fit.
    let bearing = |wanted: f64| {
        wait_for(&engine, &notices, |notice| {
            matches!(notice, MapNotice::Bearing(bearing) if (bearing - wanted + 180.0).rem_euclid(360.0) - 180.0 < 1.0
                && (bearing - wanted + 180.0).rem_euclid(360.0) - 180.0 > -1.0)
        });
    };
    engine.show_location(Some(Location { at: inside, accuracy: 0.0, heading: None }));
    engine.follow(Follow { bearing: Some(90.0), zoom: None, pitch: 40.0, looks_ahead: true });
    bearing(90.0);
    // And goes along, with the location always at the same place of the screen.
    let beside = at(17.3852, 78.4862);
    engine.show_location(Some(Location { at: beside, accuracy: 0.0, heading: None }));
    engine.follow(Follow { bearing: Some(90.0), zoom: None, pitch: 0.0, looks_ahead: false });
    let begun = Instant::now();
    wait_for(&engine, &notices, |notice| {
        matches!(notice, MapNotice::Frame(frame) if begun.elapsed() > Duration::from_millis(1500)
            && center_pixel(frame) == LOCATION_COLOR)
            || matches!(notice, MapNotice::Viewport { bounds, .. } if bounds.center().metres_to(beside) < 2.0)
    });
    engine.stop_following();
    engine.show_location(None);
    engine.turn_to(45.0);
    bearing(45.0);
    engine.fit(vec![inside], Margins::default());
    bearing(0.0);

    // Margins that leave less than there is: the place is in what is left.
    engine.fit(vec![inside], Margins { top: 40.0, bottom: 400.0, sides: 200.0 });
    wait_for(&engine, &notices, |notice| match notice {
        MapNotice::Viewport { bounds, .. } => bounds.contains(inside) && bounds.center().latitude() < 17.3849,
        MapNotice::Problem(problem) => panic!("{problem}"),
        _ => false,
    });
    engine.fly_to(inside, 13.0);
    shows(TILE_COLOR);

    // A way through the middle, the same way far off, and a fit that brings it back.
    let line = vec![at(17.385, 78.476), at(17.385, 78.496)];
    engine.show_route(vec![DrawnRoute { line: line.clone(), on_roads: true }]);
    shows(ROUTE_COLOR);
    engine.fly_to(at(17.40, 78.486), 13.0);
    shows(TILE_COLOR);
    engine.fit(line, Margins::default());
    shows(ROUTE_COLOR);
    engine.show_route(Vec::new());
    shows(TILE_COLOR);

    // A marker with a picture of the app's own.
    let pixels = MARKER_COLOR.repeat(24 * 24);
    engine.set_marker_images(vec![MarkerImage { name: "square".into(), width: 24, height: 24, pixels, scale: 1.0 }]);
    engine.show_places(vec![Marker { at: inside, image: "square".into() }]);
    engine.fly_to(inside, 13.0);
    shows(MARKER_COLOR);
    engine.show_places(Vec::new());
    shows(TILE_COLOR);

    // A touch in the middle says where that is.
    let middle = |action| Pointer { id: 0, action, x: 128.0, y: 128.0 };
    engine.pointer(middle(PointerAction::Down));
    engine.pointer(middle(PointerAction::Up));
    wait_for(&engine, &notices, |notice| match notice {
        MapNotice::Tap(tap) => {
            assert!(tap.at.metres_to(inside) < tap.metres && tap.label.is_none(), "{tap:?}");
            true
        }
        _ => false,
    });
}
