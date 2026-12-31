//! Methods for the application delegate on macOS.
//!
//! winit 0.30 makes the delegate, needs it to stay its own, and gives it no method for a quit or
//! for a file opened in Finder. So `quit` and `handed` add theirs to that delegate's class.
use objc2::msg_send;
use objc2::runtime::{AnyClass, Bool, Imp, Sel};
use objc2_app_kit::NSApplication;
use objc2_foundation::MainThreadMarker;
use std::ffi::CStr;

/// The delegate's class, once winit has made its event loop. None off the main thread.
pub(crate) fn class() -> Option<&'static AnyClass> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    // SAFETY: this is the main thread, and `delegate` only reads the property. winit keeps its
    // delegate alive for as long as the app runs.
    let delegate = unsafe { app.delegate() }?;
    // SAFETY: every object answers `class`, and a class winit registered is never freed.
    Some(unsafe { msg_send![&*delegate, class] })
}

/// Add a method to `class`. A class that has its own keeps it, and this returns false.
///
/// # Safety
///
/// `method` must be a function with the signature that `types` gives, an Objective-C type encoding.
pub(crate) unsafe fn add(class: &AnyClass, name: Sel, method: Imp, types: &CStr) -> bool {
    let class: *const AnyClass = class;
    // SAFETY: `class` is a registered class, and the runtime takes a lock of its own to add a
    // method to one. The caller answers for `method`, which lives as long as the process. The
    // runtime copies `types`. Adding never replaces a method.
    let added = unsafe {
        objc2::ffi::class_addMethod(
            class.cast_mut().cast(),
            name.as_ptr(),
            Some(method),
            types.as_ptr(),
        )
    };
    // The raw type differs between Intel and Apple silicon.
    Bool::from_raw(added).as_bool()
}
