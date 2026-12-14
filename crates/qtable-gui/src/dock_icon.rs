//! The application icon for the Dock and Cmd+Tab on macOS.
//!
//! macOS reads those icons from an app bundle, and `./qtable.sh` runs the bare `qtable-gui`
//! binary, which sits in none, so the system would show the generic executable icon. This sets
//! the icon at run time from the same `.icns` that `tools/package-macos.sh` puts in `qtable.app`;
//! inside the bundle that is the image the bundle already shows. Other platforms take their icon
//! from the window (see `window_icon` in `main.rs`) and compile none of this.

/// The macOS app icon, 16 to 1024 px with the `@2x` pairs, built by `assets/icon/build.sh`.
#[cfg(target_os = "macos")]
static ICNS: &[u8] = include_bytes!("../../../assets/icon/qtable.icns");

/// Set the Dock and Cmd+Tab icon. It does nothing off the main thread or if AppKit can't read the
/// image: a missing icon is not worth stopping the app for.
#[cfg(target_os = "macos")]
fn install() {
    use objc2::{ClassType, rc::Retained};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{MainThreadMarker, NSData};

    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(ICNS);
    let image: Option<Retained<NSImage>> = NSImage::initWithData(NSImage::alloc(), &data);
    let Some(image) = image else {
        return;
    };
    let app = NSApplication::sharedApplication(main_thread);
    // SAFETY: `image` is a live NSImage and this is the main thread, as AppKit requires.
    unsafe { app.setApplicationIconImage(Some(&image)) };
}

/// Set the icon on the first call and ignore the rest. The first timer tick is the place for it:
/// it runs on the main thread once the event loop is up and the window exists.
pub fn install_once() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(install);
}

#[cfg(not(target_os = "macos"))]
fn install() {}
