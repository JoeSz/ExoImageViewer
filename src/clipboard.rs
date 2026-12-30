// Images on the system clipboard. One clipboard object lives as long as the program: on Wayland (and X11) the
// copied image is served by its owner, so it would vanish if the object were dropped right after copying.

use std::borrow::Cow;
use std::path::PathBuf;

use image::RgbaImage;

/// (Connected when it is needed the first time: the start of the program does not wait for it.)
#[derive(Default)]
pub struct Clipboard {
    inner: Option<arboard::Clipboard>,
}

impl Clipboard {
    fn connected(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.inner.is_none() {
            let new = arboard::Clipboard::new();
            self.inner = new.map_err(|e| eprintln!("exoimageviewer: no clipboard: {e}")).ok();
        }
        self.inner.as_mut()
    }

    pub fn copy_image(&mut self, img: &RgbaImage) -> Result<(), String> {
        let clipboard = self.connected().ok_or("no clipboard")?;
        let data = arboard::ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: Cow::Borrowed(img.as_raw()),
        };
        clipboard.set_image(data).map_err(|e| e.to_string())
    }

    /// Files copied in a file manager.
    pub fn copy_text(&mut self, text: &str) -> Result<(), String> {
        self.connected().ok_or("no clipboard")?.set_text(text).map_err(|e| e.to_string())
    }

    pub fn paste_files(&mut self) -> Vec<PathBuf> {
        self.connected().and_then(|inner| inner.get().file_list().ok()).unwrap_or_default()
    }

    /// The image on the clipboard, if there is one.
    pub fn paste_image(&mut self) -> Option<RgbaImage> {
        let data = self.connected()?.get_image().ok()?;
        RgbaImage::from_raw(data.width as u32, data.height as u32, data.bytes.into_owned())
    }
}
