//! Miniquad reports X11 FocusOut, but a desktop app switch is not always
//! a minimization on Windows or macOS. Poll on the window's main thread.

#[cfg(target_os = "windows")]
pub fn foreground() -> bool {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
    }

    // SAFETY: the opaque window handle is passed straight back to User32.
    // A null or expired handle during an app switch counts as focus loss.
    unsafe {
        let window = GetForegroundWindow();
        let mut owner = 0;
        !window.is_null()
            && GetWindowThreadProcessId(window, &mut owner) != 0
            && owner == std::process::id()
    }
}

#[cfg(target_os = "macos")]
pub fn foreground() -> bool {
    use miniquad::native::apple::frameworks::{class, msg_send, sel, sel_impl, ObjcId, BOOL, NO};

    // SAFETY: the window update runs on the main thread after AppKit startup.
    // Miniquad's BOOL matches the Objective-C ABI on both Mac architectures.
    unsafe {
        let app: ObjcId = msg_send![class!(NSApplication), sharedApplication];
        let active: BOOL = msg_send![app, isActive];
        let window: ObjcId = msg_send![app, keyWindow];
        active != NO && !window.is_null()
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn foreground() -> bool {
    true
}

/// The pinned macOS backend reports occlusion internally but doesn't expose
/// the Miniquad minimize callback. AppKit's minimized state is distinct from
/// being covered by another window or losing keyboard focus.
#[cfg(target_os = "macos")]
pub fn minimized() -> bool {
    use miniquad::native::apple::frameworks::{class, msg_send, sel, sel_impl, ObjcId, BOOL, NO};

    // SAFETY: called on the AppKit thread. The NSArray and window objects
    // stay borrowed only for synchronous messages during this poll.
    unsafe {
        let app: ObjcId = msg_send![class!(NSApplication), sharedApplication];
        let windows: ObjcId = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        let mut miniaturized = false;
        for i in 0..count {
            let window: ObjcId = msg_send![windows, objectAtIndex:i];
            let mini: BOOL = msg_send![window, isMiniaturized];
            let visible: BOOL = msg_send![window, isVisible];
            if visible != NO && mini == NO {
                return false;
            }
            miniaturized |= mini != NO;
        }
        miniaturized
    }
}

#[cfg(not(target_os = "macos"))]
pub fn minimized() -> bool {
    false
}
