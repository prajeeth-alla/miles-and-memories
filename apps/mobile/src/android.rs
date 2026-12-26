//! What Android asks of the app: its entry point, and its life cycle.

use std::fs::File;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use jni::objects::{JObject, JValue};
use jni::sys::{jclass, jint};
use jni::{jni_sig, jni_str};
use slint::android::AndroidApp;
use slint::android::android_activity::{MainEvent, PollEvent};

use crate::app::Failure;
use crate::backup::Purpose;

/// The running activity, to open the file picker from.
static ANDROID: Mutex<Option<AndroidApp>> = Mutex::new(None);

// The same numbers are in MainActivity.java.
const SAVE: jint = 1;
const OPEN: jint = 2;

#[unsafe(no_mangle)]
fn android_main(android: AndroidApp) {
    let started = Instant::now();
    android_logger::init_once(
        android_logger::Config::default().with_tag("MilesAndMemories").with_max_level(log::LevelFilter::Info),
    );
    *ANDROID.lock().unwrap_or_else(PoisonError::into_inner) = Some(android.clone());
    if let Err(error) = run(android, started) {
        tracing::error!(%error, "the app can't run");
    }
    // The activity is gone after this.
    ANDROID.lock().unwrap_or_else(PoisonError::into_inner).take();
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

/// Opens the system's file picker. `backup::picked` gets the answer, if there
/// is one.
pub(crate) fn choose_file(purpose: Purpose, name: &str) -> Result<(), Failure> {
    let android = ANDROID.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or("there is no activity")?;
    let request = match purpose {
        Purpose::Save => SAVE,
        Purpose::Restore => OPEN,
    };
    // SAFETY: Android gives the process one VM, which lives as long as it does.
    let vm = unsafe { jni::JavaVM::from_raw(android.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        // SAFETY: a reference to the activity that lives until android_main ends,
        // and this runs within it.
        let activity = unsafe { JObject::from_raw(env, android.activity_as_ptr().cast()) };
        let name = env.new_string(name)?;
        let arguments = [JValue::Int(request), JValue::Object(&name)];
        env.call_method(&activity, jni_str!("chooseFile"), jni_sig!("(ILjava/lang/String;)V"), &arguments)?;
        Ok(())
    })?;
    Ok(())
}

/// `MainActivity.fileChosen`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_MainActivity_fileChosen(
    _env: *mut jni::sys::JNIEnv,
    _class: jclass,
    request: jint,
    descriptor: jint,
) {
    // SAFETY: Java detached it, so nothing else closes it.
    let file = (descriptor >= 0).then(|| File::from(unsafe { OwnedFd::from_raw_fd(descriptor) }));
    crate::backup::picked(if request == SAVE { Purpose::Save } else { Purpose::Restore }, file);
}
