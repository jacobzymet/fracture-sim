//! Hold the frame loop until the drawing surface and the OS agree on its
//! dimensions. Miniquad updates its framebuffer size after the Win32 frame
//! callback, so its dimensions alone can be stale during taskbar transitions.
#[derive(Default)]
pub struct DrawableGate {
    previous: Option<(u32, u32)>,
}

impl DrawableGate {
    pub fn reset(&mut self) {
        self.previous = None;
    }

    pub fn ready(&mut self, dims: Option<(u32, u32)>) -> bool {
        let same = dims.is_some() && self.previous == dims;
        self.previous = dims;
        same
    }
}

pub fn dimensions(w: f32, h: f32) -> Option<(u32, u32)> {
    if !w.is_finite() || !h.is_finite() || w < 2. || h < 2. {
        return None;
    }
    let reported = (w as u32, h as u32);
    actual(reported)
}

#[cfg(target_os = "windows")]
fn actual(reported: (u32, u32)) -> Option<(u32, u32)> {
    use std::ffi::c_void;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "opengl32")]
    unsafe extern "system" {
        fn wglGetCurrentDC() -> *mut c_void;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn WindowFromDC(dc: *mut c_void) -> *mut c_void;
        fn IsIconic(window: *mut c_void) -> i32;
        fn IsWindowVisible(window: *mut c_void) -> i32;
        fn GetClientRect(window: *mut c_void, rect: *mut Rect) -> i32;
    }

    // SAFETY: called on the thread with the app's WGL context. The DC and
    // HWND are borrowed from Win32 only for this synchronous poll. No
    // window hierarchy queries, callbacks or shared HWND caches are used.
    unsafe {
        let dc = wglGetCurrentDC();
        if dc.is_null() {
            return None;
        }
        let window = WindowFromDC(dc);
        if window.is_null() || IsIconic(window) != 0 || IsWindowVisible(window) == 0 {
            return None;
        }
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(window, &mut rect) == 0 {
            return None;
        }
        let w = (rect.right - rect.left).max(0) as u32;
        let h = (rect.bottom - rect.top).max(0) as u32;
        // Miniquad rounds before and after converting from Windows logical
        // coordinates. Allow rounding at fractional DPI, not old sizes.
        if w < 2 || h < 2 || w.abs_diff(reported.0) > 4 || h.abs_diff(reported.1) > 4 {
            None
        } else {
            Some(reported)
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn actual(reported: (u32, u32)) -> Option<(u32, u32)> {
    Some(reported)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_dimensions_never_enter_the_draw_loop() {
        let mut gate = DrawableGate::default();
        let old = (1280, 800);
        let full = (1920, 1080);
        for (dims, expected) in [
            (Some(old), false),
            (Some(old), true),
            (None, false),
            (Some(old), false),
            (None, false),
            (Some(full), false),
            (Some(full), true),
            (Some(old), false),
            (Some(old), true),
        ] {
            assert_eq!(gate.ready(dims), expected);
        }
        gate.reset();
        assert!(!gate.ready(Some(old)));
    }

    #[test]
    fn minimized_framebuffer_size_is_not_a_drawable() {
        assert!(dimensions(1., 1.).is_none());
        assert!(dimensions(1280., 0.).is_none());
        assert!(dimensions(f32::NAN, 800.).is_none());
    }
}
