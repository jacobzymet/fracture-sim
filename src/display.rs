//! Prefer antialiasing where the driver provides it. A Mac desktop with
//! accelerated OpenGL but no multisample format can still run the simulator.

#[cfg(any(test, target_os = "macos"))]
fn preferred(mut accepts: impl FnMut(i32) -> bool) -> Option<i32> {
    [4, 1].into_iter().find(|&samples| accepts(samples))
}

#[cfg(target_os = "macos")]
mod apple {
    use std::ffi::{c_char, c_void, CString};
    use std::ptr;
    // CGLPixelFormatAttribute values defined in Apple's OpenGL/CGLTypes.h.
    const DOUBLE_BUFFER: u32 = 5;
    const RGB_BITS: u32 = 8;
    const ALPHA_BITS: u32 = 11;
    const DEPTH_BITS: u32 = 12;
    const STENCIL_BITS: u32 = 13;
    const SAMPLE_BUFFERS: u32 = 55;
    const SAMPLES: u32 = 56;
    const MULTISAMPLE: u32 = 59;
    const ACCELERATED: u32 = 73;
    const PROFILE: u32 = 99;
    const CORE_32: u32 = 0x3200;

    #[link(name = "OpenGL", kind = "framework")]
    unsafe extern "C" {
        fn CGLChoosePixelFormat(
            attrs: *const u32,
            format: *mut *mut c_void,
            count: *mut i32,
        ) -> i32;
        fn CGLReleasePixelFormat(format: *mut c_void);
        fn CGLCreateContext(format: *mut c_void, share: *mut c_void, ctx: *mut *mut c_void) -> i32;
        fn CGLReleaseContext(ctx: *mut c_void);
        fn CGLSetCurrentContext(ctx: *mut c_void) -> i32;
    }
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    struct Format(*mut c_void);
    impl Drop for Format {
        fn drop(&mut self) {
            // SAFETY: constructed only for a retained CGL pixel format.
            unsafe {
                CGLReleasePixelFormat(self.0);
            }
        }
    }

    struct Current(*mut c_void);
    impl Drop for Current {
        fn drop(&mut self) {
            // SAFETY: the one-off capture owns this thread's only GL context.
            unsafe {
                CGLSetCurrentContext(ptr::null_mut());
                CGLReleaseContext(self.0);
            }
        }
    }

    pub(super) fn available(samples: i32, accelerated: bool) -> bool {
        choose(samples, accelerated).is_some()
    }

    fn choose(samples: i32, accelerated: bool) -> Option<Format> {
        let mut attrs = Vec::with_capacity(20);
        if accelerated {
            attrs.push(ACCELERATED);
        }
        attrs.extend([
            DOUBLE_BUFFER,
            PROFILE,
            CORE_32,
            RGB_BITS,
            24,
            ALPHA_BITS,
            8,
            DEPTH_BITS,
            24,
            STENCIL_BITS,
            8,
        ]);
        if samples > 1 {
            attrs.extend([MULTISAMPLE, SAMPLE_BUFFERS, 1, SAMPLES, samples as u32]);
        } else {
            attrs.extend([SAMPLE_BUFFERS, 0]);
        }
        attrs.push(0);
        let mut format = ptr::null_mut();
        let mut count = 0;
        // SAFETY: attribute list is zero-terminated, both out-parameters stay
        // valid throughout the call and each acquired format is released once.
        unsafe {
            let result = CGLChoosePixelFormat(attrs.as_ptr(), &mut format, &mut count);
            let ok = result == 0 && !format.is_null() && count > 0;

            eprintln!(
                "CGL: accelerated={accelerated} samples={samples} code={result} formats={count}"
            );
            if format.is_null() {
                None
            } else {
                Some(Format(format)).filter(|_| ok)
            }
        }
    }

    // Miniquad's Cocoa window requests a hardware-accelerated pixel format.
    // VM-only, screenshot-only fallback: ask CGL for the nonaccelerated format
    // and use the same render backend with an explicit framebuffer.
    pub(crate) fn mac_capture(opt: crate::Options) -> Result<(), Box<dyn std::error::Error>> {
        let fmt = choose(1, false).ok_or("no software CGL pixel format")?;
        let mut raw = ptr::null_mut();
        // SAFETY: fmt stays alive through creation, the context is not shared,
        // and the framework remains linked for the lifetime of the executable.
        let result = unsafe { CGLCreateContext(fmt.0, ptr::null_mut(), &mut raw) };
        if result != 0 || raw.is_null() {
            return Err(format!("CGLCreateContext: {result}").into());
        }
        let _current = Current(raw);
        // SAFETY: Current holds the context until the renderer has been dropped.
        let result = unsafe { CGLSetCurrentContext(raw) };
        if result != 0 {
            return Err(format!("CGLSetCurrentContext: {result}").into());
        }
        miniquad::gl::load_gl_funcs(|name| {
            let name = CString::new(name).ok()?;
            // SAFETY: RTLD_DEFAULT is (void *)-2 on Darwin. Miniquad converts
            // the untyped address to the signature for this exact GL entry.
            unsafe {
                let addr = dlsym((-2_isize) as *mut c_void, name.as_ptr());
                if addr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<*mut c_void, unsafe extern "C" fn()>(
                        addr,
                    ))
                }
            }
        });
        println!("Renderer: software CGL (offscreen)");
        let w = opt.width as u32;
        let h = opt.height as u32;
        let ctx = Box::new(miniquad::GlContext::new());
        let mut app = crate::App::new(opt, ctx, glam::vec2(w as f32, h as f32));
        app.capture_offscreen(w, h)
    }
}

#[cfg(target_os = "macos")]
pub(crate) use apple::mac_capture;

#[cfg(target_os = "macos")]
pub fn sample_count() -> Result<i32, &'static str> {
    if let Some(n) = preferred(|samples| apple::available(samples, true)) {
        return Ok(n);
    }
    if apple::available(1, false) {
        Err("The system offers a software pixel format only. Run the desktop build on a Mac with accelerated OpenGL; --smoke runs without a GPU.")
    } else {
        Err("No OpenGL core pixel format is available. Run the desktop build on a Mac with an active graphics display; --smoke runs without a GPU.")
    }
}

#[cfg(not(target_os = "macos"))]
pub fn sample_count() -> Result<i32, &'static str> {
    Ok(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_multisampling_is_better_than_no_window() {
        assert_eq!(preferred(|_| true), Some(4));
        assert_eq!(preferred(|samples| samples == 1), Some(1));
        assert_eq!(preferred(|_| false), None);
    }
}
