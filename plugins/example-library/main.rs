// Example of a plugin that is loaded into ExoImageViewer (docs/plugins.md). Build it with:
//   rustc --edition 2021 -O --crate-type cdylib -o example-library.so main.rs      (Windows: .dll, macOS: .dylib)
// and put the library together with plugin.toml into the folder plugins/example-library.

use std::ffi::{c_char, c_void, CStr, CString};

// The same as in docs/exoimageviewer_plugin.h.
#[repr(C)]
pub struct ExoImage {
    size: u32,
    width: u32,
    height: u32,
    channels: u32,
    stride: u64,
    pixels: *const u8,
    path: *const c_char,
}

#[repr(C)]
pub struct ExoHost {
    size: u32,
    context: *mut c_void,
    new_image: extern "C" fn(*mut c_void, u32, u32, u32) -> *mut u8,
    set_text: extern "C" fn(*mut c_void, *const c_char),
    progress: extern "C" fn(*mut c_void, f32) -> i32,
    fail: extern "C" fn(*mut c_void, *const c_char),
}

#[no_mangle]
pub extern "C" fn exoimageviewer_plugin_api() -> u32 {
    1
}

/// 0: it worked.
///
/// # Safety
/// Called by the viewer with structures that live until this returns.
#[no_mangle]
pub unsafe extern "C" fn exoimageviewer_plugin_run(
    action: *const c_char,
    image: *const ExoImage,
    host: *const ExoHost,
) -> i32 {
    let (action, image, host) = unsafe { (CStr::from_ptr(action), &*image, &*host) };
    match action.to_bytes() {
        b"negative" => unsafe { negative(image, host) },
        b"describe" => {
            let path = unsafe { CStr::from_ptr(image.path) }.to_string_lossy();
            let text = CString::new(format!("{} x {}\n{path}", image.width, image.height)).unwrap_or_default();
            (host.set_text)(host.context, text.as_ptr());
            0
        }
        b"slow" => {
            for step in 0..100 {
                if (host.progress)(host.context, step as f32 / 100.0) != 0 {
                    return 1;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            0
        }
        _ => {
            (host.fail)(host.context, c"unknown action".as_ptr());
            1
        }
    }
}

unsafe fn negative(image: &ExoImage, host: &ExoHost) -> i32 {
    let target = (host.new_image)(host.context, image.width, image.height, image.channels);
    if target.is_null() {
        // The viewer already knows why.
        return 1;
    }
    let (channels, row) = (image.channels as usize, image.width as usize * image.channels as usize);
    for y in 0..image.height as usize {
        let from = unsafe { std::slice::from_raw_parts(image.pixels.add(y * image.stride as usize), row) };
        let to = unsafe { std::slice::from_raw_parts_mut(target.add(y * row), row) };
        for (to, from) in to.chunks_exact_mut(channels).zip(from.chunks_exact(channels)) {
            to.copy_from_slice(from);
            to[..3].iter_mut().for_each(|value| *value = 255 - *value);
        }
        if (host.progress)(host.context, (y + 1) as f32 / image.height as f32) != 0 {
            return 1;
        }
    }
    0
}
