// Screenshots through KWin's own interface (org.kde.KWin.ScreenShot2, Plasma 5.27+): each monitor at its native
// resolution. KWin writes the raw pixels into a pipe this program passes along with the call. KWin only answers
// programs whose .desktop file allows it (X-KDE-DBUS-Restricted-Interfaces, see the system integration);
// otherwise the call fails and the caller uses Spectacle.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsFd;

use image::RgbaImage;
use zbus::zvariant::{Fd, OwnedValue, Value};

const PATH: &str = "/org/kde/KWin/ScreenShot2";
const INTERFACE: &str = "org.kde.KWin.ScreenShot2";

/// `frame`: for a window, with its title bar and frame.
fn options(frame: Option<bool>) -> HashMap<&'static str, Value<'static>> {
    let mut options = HashMap::new();
    options.insert("native-resolution", Value::from(true));
    options.insert("include-cursor", Value::from(super::with_pointer()));
    if let Some(frame) = frame {
        options.insert("include-decoration", Value::from(frame));
        options.insert("include-shadow", Value::from(false));
    }
    options
}

/// One monitor by its name ("eDP-1", as kscreen-doctor shows it).
pub fn capture_screen(name: &str) -> Result<RgbaImage, String> {
    capture("CaptureScreen", Some(name), None)
}

pub fn capture_active_screen() -> Result<RgbaImage, String> {
    capture("CaptureActiveScreen", None, None)
}

pub fn capture_active_window(frame: bool) -> Result<RgbaImage, String> {
    capture("CaptureActiveWindow", None, Some(frame))
}

/// Calls `method` with a pipe for the pixels and reads them while KWin writes.
fn capture(method: &str, screen: Option<&str>, frame: Option<bool>) -> Result<RgbaImage, String> {
    let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
    let (mut reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    // Read on another thread: KWin may write more than the pipe holds before the call returns.
    let pixels = std::thread::spawn(move || {
        let mut data = Vec::new();
        reader.read_to_end(&mut data).map(|_| data)
    });
    let reply = {
        let fd = Fd::from(writer.as_fd());
        match screen {
            Some(name) => conn.call_method(
                Some("org.kde.KWin"),
                PATH,
                Some(INTERFACE),
                method,
                &(name, options(frame), fd),
            ),
            None => {
                conn.call_method(Some("org.kde.KWin"), PATH, Some(INTERFACE), method, &(options(frame), fd))
            }
        }
    };
    // Our end of the pipe is closed now: the reader sees the end once KWin has written and closed its copy.
    drop(writer);
    let results: HashMap<String, OwnedValue> =
        reply.map_err(|e| e.to_string())?.body().deserialize().map_err(|e| e.to_string())?;
    let data =
        pixels.join().map_err(|_| "reading the screenshot failed".to_string())?.map_err(|e| e.to_string())?;
    let number = |key: &str| -> Result<u32, String> {
        results
            .get(key)
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| format!("KWin gave no {key}"))
    };
    raw_to_rgba(&data, number("width")?, number("height")?, number("stride")?, number("format")?)
        .ok_or_else(|| "KWin sent a picture in an unknown format".to_string())
}

/// KWin's raw picture (a QImage buffer) as RGBA. QImage formats: 4/5/6 = (A)RGB32 = B,G,R,A bytes in memory;
/// 16/17/18 = RGBX/RGBA8888 = R,G,B,A bytes. Premultiplied alpha (6, 18) is undone.
pub fn raw_to_rgba(data: &[u8], width: u32, height: u32, stride: u32, format: u32) -> Option<RgbaImage> {
    let (bgr, premultiplied, opaque) = match format {
        4 => (true, false, true),
        5 => (true, false, false),
        6 => (true, true, false),
        16 => (false, false, true),
        17 => (false, false, false),
        18 => (false, true, false),
        _ => return None,
    };
    let (w, h, stride) = (width as usize, height as usize, stride as usize);
    if w == 0 || h == 0 || stride < w * 4 || data.len() < stride * (h - 1) + w * 4 {
        return None;
    }
    let mut out = RgbaImage::new(width, height);
    for (y, row) in out.rows_mut().enumerate() {
        let src = &data[y * stride..y * stride + w * 4];
        for (pixel, s) in row.zip(src.as_chunks::<4>().0) {
            let (r, g, b) = if bgr { (s[2], s[1], s[0]) } else { (s[0], s[1], s[2]) };
            let a = if opaque { 255 } else { s[3] };
            let undo = |c: u8| {
                if premultiplied && a > 0 && a < 255 {
                    ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                } else {
                    c
                }
            };
            *pixel = image::Rgba([undo(r), undo(g), undo(b), a]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_to_rgba() {
        // 2x1, stride 12 (4 bytes of padding): blue, half-transparent premultiplied red.
        let data = [255, 0, 0, 255, 0, 0, 128, 128, 9, 9, 9, 9];
        let img = raw_to_rgba(&data, 2, 1, 12, 6).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(img.get_pixel(1, 0).0, [255, 0, 0, 128]);
        // RGB32: the alpha byte is ignored.
        let img = raw_to_rgba(&[1, 2, 3, 0], 1, 1, 4, 4).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [3, 2, 1, 255]);
        assert!(raw_to_rgba(&data, 2, 1, 12, 99).is_none());
        assert!(raw_to_rgba(&data, 4, 1, 12, 6).is_none(), "too little data");
    }
}
