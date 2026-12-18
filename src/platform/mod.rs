#[cfg(all(
	unix,
	not(any(
		target_os = "macos",
		target_os = "ios",
		target_os = "tvos",
		target_os = "watchos",
		target_os = "visionos",
		target_os = "android",
		target_os = "emscripten"
	))
))]
mod linux;
#[cfg(all(
	unix,
	not(any(
		target_os = "macos",
		target_os = "ios",
		target_os = "tvos",
		target_os = "watchos",
		target_os = "visionos",
		target_os = "android",
		target_os = "emscripten"
	))
))]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "macos")]
mod osx;
#[cfg(target_os = "macos")]
pub use osx::*;

#[cfg(any(target_os = "ios", target_os = "tvos", target_os = "watchos", target_os = "visionos"))]
mod unsupported;
#[cfg(any(
	target_os = "ios",
	target_os = "tvos",
	target_os = "watchos",
	target_os = "visionos"
))]
pub(crate) use unsupported::*;
