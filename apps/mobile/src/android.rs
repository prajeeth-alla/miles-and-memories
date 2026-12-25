//! What Android asks of the app: its entry point, and its life cycle.

use std::time::Instant;

use slint::android::AndroidApp;
use slint::android::android_activity::{MainEvent, PollEvent};

#[unsafe(no_mangle)]
fn android_main(android: AndroidApp) {
    let started = Instant::now();
    android_logger::init_once(
        android_logger::Config::default().with_tag("MilesAndMemories").with_max_level(log::LevelFilter::Info),
    );
    if let Err(error) = run(android, started) {
        tracing::error!(%error, "the app can't run");
    }
}

fn run(android: AndroidApp, started: Instant) -> Result<(), Box<dyn std::error::Error>> {
    let data = android.internal_data_path().ok_or("the app has no data directory")?;
    // SAFETY: Android gives the process one VM, which lives as long as it does.
    let vm = unsafe { jni::JavaVM::from_raw(android.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        // SAFETY: this thread's environment, and the activity, which outlives
        // android_main. The map keeps a reference of its own.
        unsafe { mm_map_core::init_android(env.get_raw().cast(), android.activity_as_ptr()) }
    })?;
    slint::android::init_with_event_listener(android, |event| match event {
        PollEvent::Main(MainEvent::Resume { .. }) => crate::app::set_foreground(true),
        PollEvent::Main(MainEvent::Pause | MainEvent::Stop) => crate::app::set_foreground(false),
        PollEvent::Main(MainEvent::LowMemory) => crate::app::trim_memory(),
        _ => {}
    })?;
    crate::app::run(&data, started)
}
