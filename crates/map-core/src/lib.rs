//! The map: rendering, gestures and offline regions, behind types of our own,
//! so that the map engine can be replaced without touching the app.
//!
//! [`MapEngine`] owns a thread that draws the map offscreen and hands each
//! frame to the app as pixels.

mod engine;
mod glide;
mod region;
mod style;

pub use engine::{
    DrawnRoute, Follow, Frame, FrameTimings, HEADING_IMAGE, Label, Location, MapConfig, MapEngine, MapNotice, Margins,
    Marker, MarkerImage, Passed, Pinch, Pointer, PointerAction, Tap,
};
pub use region::{DownloadLimits, RegionError, RegionEstimate, RegionPlan, RegionProgress, SavedRegion};
pub use style::{Ground, MapStyle, TileSource};

/// Gives the engine the app's Java VM and context, which its HTTP requests go
/// through. Call it once, before [`MapEngine::start`].
///
/// # Safety
///
/// `jni_env` is the calling thread's `JNIEnv*` and `context` a live reference
/// to an Android `Context`.
#[cfg(target_os = "android")]
pub unsafe fn init_android(
    jni_env: *mut std::ffi::c_void,
    context: *mut std::ffi::c_void,
) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: the caller's contract is the same.
    unsafe { mln_rs::mln_engine::storage::android::init(jni_env, context) }.map_err(Into::into)
}
