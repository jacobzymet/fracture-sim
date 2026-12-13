//! Prefer antialiasing where the driver provides it. A Mac desktop with
//! accelerated OpenGL but no multisample format can still run the simulator.

#[cfg(any(test, target_os = "macos"))]
fn preferred(mut accepts: impl FnMut(i32) -> bool) -> Option<i32> {
    [4, 1].into_iter().find(|&samples| accepts(samples))
}

#[cfg(target_os = "macos")]
mod apple {
    use std::ffi::c_void;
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
    }

    pub(super) fn available(samples: i32, accelerated: bool) -> bool {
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
            if !format.is_null() {
                CGLReleasePixelFormat(format);
            }
            eprintln!(
                "CGL: accelerated={accelerated} samples={samples} code={result} formats={count}"
            );
            ok
        }
    }
}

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
