mod range;
pub use range::RangeReader;

#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
mod eq;
#[cfg(not(target_os = "android"))]
pub use desktop::PlayerHandle;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::PlayerHandle;
