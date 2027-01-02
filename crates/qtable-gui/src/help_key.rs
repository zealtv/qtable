//! ⌘? on macOS, handed to the window.
//!
//! macOS keeps ⌘? for an app's Help menu. It reaches the application and goes no further: with no Help menu nothing
//! happens, a menu item that claims it isn't called, and with a Help menu that one opens (pressed by hand on macOS 14,
//! 2027-01-02). So this hears the key before AppKit does, gives it to what has the keys in the window in front, and
//! tells AppKit it is dealt with. What the key does is up to the text it was pressed in, as on Linux.

/// Hear the key from the first call on. Like the Dock icon, it waits for the first timer tick.
pub(crate) fn install_once() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(appkit::install);
}

#[cfg(not(target_os = "macos"))]
mod appkit {
    pub(super) fn install() {}
}

#[cfg(target_os = "macos")]
mod appkit {
    use block2::RcBlock;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventModifierFlags as Flags};
    use objc2_foundation::MainThreadMarker;
    use std::ptr::{NonNull, null_mut};

    pub(super) fn install() {
        let heard = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit gives the monitor a live event, for as long as the call lasts.
            match handed_over(unsafe { event.as_ref() }) {
                true => null_mut(),
                false => event.as_ptr(),
            }
        });
        // SAFETY: the block has the signature the mask's monitor is called with, and AppKit keeps a copy of it. The
        // monitor is never removed, so what it returns isn't needed.
        let _ = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &heard)
        };
    }

    /// Gives ⌘? to what has the keys. False for any other key, and where a dialog of the system's has them.
    fn handed_over(event: &NSEvent) -> bool {
        // SAFETY: these only read a live key event.
        let (typed, flags) =
            unsafe { (event.charactersIgnoringModifiers(), event.modifierFlags()) };
        if !typed.is_some_and(|typed| asks(&typed.to_string(), flags)) {
            return false;
        }
        let Some(main_thread) = MainThreadMarker::new() else {
            return false;
        };
        let app = NSApplication::sharedApplication(main_thread);
        // SAFETY: this is the main thread, and it only reads the property.
        if unsafe { app.modalWindow() }.is_some() {
            return false;
        }
        let Some(keys) = app.keyWindow().and_then(|window| window.firstResponder()) else {
            return false;
        };
        // SAFETY: a responder takes any key event, on the main thread. winit's view only queues it.
        unsafe { keys.keyDown(event) };
        true
    }

    /// Whether this is ⌘?, wherever the keyboard has its ?. `typed` heeds Shift alone.
    pub(super) fn asks(typed: &str, flags: Flags) -> bool {
        let others = Flags::NSEventModifierFlagControl.0 | Flags::NSEventModifierFlagOption.0;
        typed == "?" && flags.contains(Flags::NSEventModifierFlagCommand) && flags.0 & others == 0
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::appkit::asks;
    use objc2_app_kit::NSEventModifierFlags as Flags;

    #[test]
    fn only_command_question_mark_is_taken_from_the_system() {
        let command = Flags::NSEventModifierFlagCommand;
        let shift = Flags::NSEventModifierFlagShift;
        let with = |more: Flags| Flags(command.0 | shift.0 | more.0);
        assert!(asks("?", with(Flags(0))));
        // A keyboard with ? on a key of its own, and Caps Lock on.
        assert!(asks("?", command));
        assert!(asks("?", with(Flags::NSEventModifierFlagCapsLock)));
        assert!(!asks("/", command), "⌘/ makes a comment");
        assert!(!asks("?", shift), "typed as text");
        assert!(!asks("?", with(Flags::NSEventModifierFlagOption)));
        assert!(!asks("?", with(Flags::NSEventModifierFlagControl)));
        assert!(!asks("Z", with(Flags(0))));
    }
}
