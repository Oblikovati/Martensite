//! An interactive Vulkan viewport in a real Cocoa window, end to end on macOS: AppKit
//! window, CAMetalLayer, VK_EXT_metal_surface on MoltenVK, swapchain, and a shaded B-rep
//! scene (a sphere and a box) drawn through the AIS interactive context.
//!
//! Before the window loop it asserts that the presented frame holds shaded geometry, not
//! only background. The window then stays up while the camera turns; resize it to exercise
//! `MustBeResized`, or close it to finish early. Run in a macOS login session with
//! `cargo run -p martensite-vulkan --example metal_window_presentation [-- --seconds N]`.
// Every platform gets a `main`: `cargo test` builds examples, and a `no_main` binary does
// not link on Linux (lld: undefined symbol: main).
#[cfg(target_os = "macos")]
#[path = "support/device_options.rs"]
mod device_options;
#[cfg(target_os = "macos")]
#[path = "support/metal_viewport.rs"]
mod metal_viewport;
#[cfg(target_os = "macos")]
#[path = "support/metal_window_events.rs"]
mod metal_window_events;

#[cfg(target_os = "macos")]
fn main() {
    metal_viewport::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("metal_window_presentation: AppKit and Metal exist only on macOS; nothing to run");
}
