//! What Android asks of the app: its entry point, and its life cycle.

use std::fs::File;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use jni::objects::{JByteArray, JObject, JString, JValue};
use jni::sys::{jclass, jint};
use jni::{jni_sig, jni_str};
use slint::android::AndroidApp;
use slint::android::android_activity::{MainEvent, PollEvent};

use crate::app::{Controller, Failure, with_controller};
use crate::backup::Purpose;
use crate::location::LocationNews;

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
    let request = match purpose {
        Purpose::Save => SAVE,
        Purpose::Restore => OPEN,
    };
    with_activity(|env, activity| {
        let name = env.new_string(name)?;
        let arguments = [JValue::Int(request), JValue::Object(&name)];
        env.call_method(activity, jni_str!("chooseFile"), jni_sig!("(ILjava/lang/String;)V"), &arguments)?;
        Ok(())
    })
}

/// Follows the phone's position, which `location::arrived` gets.
pub(crate) fn follow_location(ask: bool) {
    report(with_activity(|env, activity| {
        env.call_method(activity, jni_str!("followLocation"), jni_sig!("(Z)V"), &[JValue::Bool(ask)])?;
        Ok(())
    }));
}

pub(crate) fn stop_location() {
    report(with_activity(|env, activity| {
        env.call_method(activity, jni_str!("stopLocation"), jni_sig!("()V"), &[])?;
        Ok(())
    }));
}

/// Opens the app's page in the settings, for its permission, or the switch for
/// the whole phone.
pub(crate) fn open_location_settings(permission: bool) {
    report(with_activity(|env, activity| {
        env.call_method(activity, jni_str!("openLocationSettings"), jni_sig!("(Z)V"), &[JValue::Bool(permission)])?;
        Ok(())
    }));
}

/// While someone is guided, the screen stays on.
pub(crate) fn guide(on: bool) {
    report(with_activity(|env, activity| {
        env.call_method(activity, jni_str!("guide"), jni_sig!("(Z)V"), &[JValue::Bool(on)])?;
        Ok(())
    }));
}

/// Follows the way the phone points, which `Controller::points_to` gets.
/// False if the phone has no compass.
pub(crate) fn follow_compass(on: bool) -> bool {
    let has = with_activity(|env, activity| {
        Ok(env.call_method(activity, jni_str!("followCompass"), jni_sig!("(Z)Z"), &[JValue::Bool(on)])?.z()?)
    });
    has.unwrap_or(false)
}

/// `Controller::voices_ready` hears when they are there.
pub(crate) fn load_voices() {
    call(jni_str!("loadVoices"));
}

pub(crate) fn hush() {
    call(jni_str!("hush"));
}

pub(crate) fn open_voice_settings() {
    call(jni_str!("openVoiceSettings"));
}

pub(crate) fn voices() -> String {
    text(jni_str!("voices"))
}

/// Reads it out, with the voice of this name or with the phone's usual one.
pub(crate) fn say(words: &str, voice: &str) {
    report(with_activity(|env, activity| {
        let (words, voice) = (env.new_string(words)?, env.new_string(voice)?);
        let arguments = [JValue::Object(&words), JValue::Object(&voice)];
        env.call_method(activity, jni_str!("say"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &arguments)?;
        Ok(())
    }));
}

pub(crate) fn can_listen() -> bool {
    let can = with_activity(|env, activity| {
        Ok(env.call_method(activity, jni_str!("canListen"), jni_sig!("()Z"), &[])?.z()?)
    });
    can.unwrap_or(false)
}

/// Opens the phone's voice input.
pub(crate) fn listen(prompt: &str) {
    report(with_activity(|env, activity| {
        let prompt = env.new_string(prompt)?;
        env.call_method(activity, jni_str!("listen"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&prompt)])?;
        Ok(())
    }));
}

fn call(method: &'static jni::strings::JNIStr) {
    report(with_activity(|env, activity| {
        env.call_method(activity, method, jni_sig!("()V"), &[])?;
        Ok(())
    }));
}

fn text(method: &'static jni::strings::JNIStr) -> String {
    let text = with_activity(|env, activity| {
        let text = env.call_method(activity, method, jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        env.cast_local::<JString>(text)?.try_to_string(env)
    });
    text.unwrap_or_default()
}

pub(crate) fn open_link(url: &str) {
    report(with_activity(|env, activity| {
        let url = env.new_string(url)?;
        env.call_method(activity, jni_str!("openLink"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&url)])?;
        Ok(())
    }));
}

/// Whether the person turned the system's animations off.
pub(crate) fn wants_stillness() -> bool {
    let still = with_activity(|env, activity| {
        Ok(env.call_method(activity, jni_str!("wantsStillness"), jni_sig!("()Z"), &[])?.z()?)
    });
    still.unwrap_or(false)
}

/// Encrypts with a key that stays in the phone's keystore.
pub(crate) fn seal(secret: &[u8]) -> Result<Vec<u8>, Failure> {
    convert(jni_str!("seal"), secret)
}

pub(crate) fn unseal(sealed: &[u8]) -> Result<Vec<u8>, Failure> {
    convert(jni_str!("unseal"), sealed)
}

/// Opens the picker for photos or for documents. `keepsakes::taken` hears of
/// what was chosen, also when it was nothing.
pub(crate) fn take_files(photos: bool) -> Result<(), Failure> {
    with_activity(|env, activity| {
        env.call_method(activity, jni_str!("takeFiles"), jni_sig!("(Z)V"), &[JValue::Bool(photos)])?;
        Ok(())
    })
}

pub(crate) fn taken() -> String {
    text(jni_str!("taken"))
}

/// Width, height and pages in four bytes each, and the pixels. It takes a
/// while, so it is for another thread, and holds nothing up.
pub(crate) fn picture(path: &str, sealed: bool, page: i32, limit: i32) -> Result<Vec<u8>, Failure> {
    let activity = with_activity(|env, activity| env.new_global_ref(activity))?;
    let vm = jni::JavaVM::singleton()?;
    let bytes = vm.attach_current_thread(|env| -> Result<_, jni::errors::Error> {
        let result = (|| {
            let path = env.new_string(path)?;
            let arguments = [JValue::Object(&path), JValue::Bool(sealed), JValue::Int(page), JValue::Int(limit)];
            let bytes = env
                .call_method(&activity, jni_str!("picture"), jni_sig!("(Ljava/lang/String;ZII)[B"), &arguments)?
                .l()?;
            let bytes = env.cast_local::<JByteArray>(bytes)?;
            env.convert_byte_array(&bytes)
        })();
        if env.exception_check() {
            env.exception_clear();
        }
        result
    })?;
    Ok(bytes)
}

pub(crate) fn has_screen_lock() -> bool {
    let has = with_activity(|env, activity| {
        Ok(env.call_method(activity, jni_str!("hasScreenLock"), jni_sig!("()Z"), &[])?.z()?)
    });
    // Without an answer, the documents stay behind the question.
    has.unwrap_or(true)
}

/// `Controller::unlocked` hears the answer.
pub(crate) fn ask_for_screen_lock(title: &str) {
    report(with_activity(|env, activity| {
        let title = env.new_string(title)?;
        let method = jni_str!("askForScreenLock");
        env.call_method(activity, method, jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&title)])?;
        Ok(())
    }));
}

pub(crate) fn hide_in_recents(hide: bool) {
    report(with_activity(|env, activity| {
        env.call_method(activity, jni_str!("hideInRecents"), jni_sig!("(Z)V"), &[JValue::Bool(hide)])?;
        Ok(())
    }));
}

/// `day` is its midnight in UTC, in milliseconds. False if the phone has no
/// calendar.
pub(crate) fn add_to_calendar(title: &str, day: i64) -> bool {
    let added = with_activity(|env, activity| {
        let title = env.new_string(title)?;
        let arguments = [JValue::Object(&title), JValue::Long(day)];
        Ok(env.call_method(activity, jni_str!("addToCalendar"), jni_sig!("(Ljava/lang/String;J)Z"), &arguments)?.z()?)
    });
    added.unwrap_or(false)
}

fn convert(method: &'static jni::strings::JNIStr, bytes: &[u8]) -> Result<Vec<u8>, Failure> {
    with_activity(|env, activity| {
        let bytes = env.byte_array_from_slice(bytes)?;
        let result = env.call_method(activity, method, jni_sig!("([B)[B"), &[JValue::Object(&bytes)])?.l()?;
        let result = env.cast_local::<JByteArray>(result)?;
        env.convert_byte_array(&result)
    })
}

fn report(result: Result<(), Failure>) {
    if let Err(error) = result {
        tracing::warn!(%error, "android");
    }
}

fn with_activity<T>(
    action: impl FnOnce(&mut jni::Env<'_>, &JObject<'_>) -> Result<T, jni::errors::Error>,
) -> Result<T, Failure> {
    // Held throughout, so that android_main can't end, and the activity with it.
    let android = ANDROID.lock().unwrap_or_else(PoisonError::into_inner);
    let android = android.as_ref().ok_or("there is no activity")?;
    // SAFETY: Android gives the process one VM, which lives as long as it does.
    let vm = unsafe { jni::JavaVM::from_raw(android.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| -> Result<T, jni::errors::Error> {
        // SAFETY: a reference to the activity that lives until android_main
        // ends, and ANDROID's lock keeps it from that.
        let activity = unsafe { JObject::from_raw(env, android.activity_as_ptr().cast()) };
        let result = action(env, &activity);
        if env.exception_check() {
            env.exception_clear();
        }
        result
    })?;
    Ok(result)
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

/// `Locator.located`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_Locator_located(
    _env: *mut jni::sys::JNIEnv,
    _class: jclass,
    latitude: f64,
    longitude: f64,
    accuracy: f32,
    speed: f32,
    direction: f32,
) {
    if let Some(location) = crate::location::location(latitude, longitude, accuracy, direction) {
        let speed = speed.is_finite().then(|| speed.max(0.0).into());
        crate::location::arrived(LocationNews::At(location, speed));
    }
}

/// `Compass.pointsTo`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_Compass_pointsTo(
    _env: *mut jni::sys::JNIEnv,
    _class: jclass,
    degrees: f64,
) {
    tell(move |controller| controller.points_to(degrees));
}

/// `Speaker.voicesReady`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_Speaker_voicesReady(_env: *mut jni::sys::JNIEnv, _class: jclass) {
    tell(|controller| controller.voices_ready(&voices()));
}

/// `MainActivity.wordsHeard`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_MainActivity_wordsHeard(_env: *mut jni::sys::JNIEnv, _class: jclass) {
    tell(|controller| controller.words_heard(&text(jni_str!("heard"))));
}

/// `MainActivity.filesTaken`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_MainActivity_filesTaken(_env: *mut jni::sys::JNIEnv, _class: jclass) {
    tell(Controller::use_taken_files);
}

/// `MainActivity.unlocked`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_MainActivity_unlocked(
    _env: *mut jni::sys::JNIEnv,
    _class: jclass,
    yes: jni::sys::jboolean,
) {
    tell(move |controller| controller.unlocked(yes));
}

fn tell(news: impl FnOnce(&Controller) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_controller(|controller| news(controller)));
}

/// `Locator.stateChanged`. The same numbers are in Locator.java.
#[unsafe(no_mangle)]
extern "system" fn Java_app_milesandmemories_Locator_stateChanged(
    _env: *mut jni::sys::JNIEnv,
    _class: jclass,
    state: jint,
) {
    crate::location::arrived(match state {
        0 => LocationNews::Searching,
        1 => LocationNews::NotAllowed,
        2 => LocationNews::Denied,
        _ => LocationNews::Off,
    });
}
