// Files of programs that paint in layers (Photoshop, Krita, OpenRaster, GIMP). What stands at their beginning is read here; the
// picture by a plugin of the viewer (`read_layers_with`), or, without the feature "layers-by-plugin", here.

use std::io::{BufReader, Cursor};
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};

use layered::{Error, Picture};

use super::load::LoadError;

pub use layered::Kind as LayeredKind;

/// A file, or its content in the memory (it was encrypted): that must not come to a disk.
#[derive(Clone, Copy)]
pub enum LayeredFile<'a> {
    Path(&'a Path),
    Data(&'a [u8]),
}

/// Gives the pixels and their colour profile. Waits: not on the UI thread.
pub type LayersReader =
    dyn Fn(LayeredFile) -> Result<(image::DynamicImage, Option<Vec<u8>>), LoadError> + Send + Sync;

static READER: RwLock<Option<Arc<LayersReader>>> = RwLock::new(None);

/// Who reads the pictures from now on.
pub fn read_layers_with(reader: Option<Arc<LayersReader>>) {
    *READER.write().unwrap_or_else(PoisonError::into_inner) = reader;
}

/// False: the plugin for it is not there.
pub fn can_read_layers() -> bool {
    !cfg!(feature = "layers-by-plugin") || READER.read().unwrap_or_else(PoisonError::into_inner).is_some()
}

impl From<Error> for LoadError {
    fn from(err: Error) -> LoadError {
        match err {
            Error::Io(err) => LoadError::Io(err),
            Error::Unsupported => LoadError::Unsupported,
            Error::TooLarge { width, height } => LoadError::TooLarge { width, height },
            other => LoadError::Decode(other.to_string()),
        }
    }
}

pub(super) fn load(file: LayeredFile) -> Result<Picture, LoadError> {
    let reader = READER.read().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(reader) = reader {
        return reader(file).map(|(image, profile)| Picture { image, profile });
    }
    if cfg!(feature = "layers-by-plugin") {
        return Err(LoadError::NoPlugin);
    }
    Ok(match file {
        LayeredFile::Path(path) => {
            layered::read(&mut BufReader::with_capacity(1 << 18, std::fs::File::open(path)?))?
        }
        LayeredFile::Data(data) => layered::read(&mut Cursor::new(data))?,
    })
}

pub(super) fn head(path: &Path) -> Result<(u32, u32), LoadError> {
    Ok(layered::size(&mut BufReader::new(super::opened::open(path)?))?)
}

/// EXIF, XMP, IPTC and the colour profile: only Photoshop has them beside the picture.
pub(super) fn notes(path: &Path) -> Option<layered::psd::Notes> {
    layered::psd::notes(&mut BufReader::new(super::opened::open(path).ok()?))
}

#[cfg(all(test, not(feature = "layers-by-plugin")))]
mod tests {
    use crate::image_io::{load_image, read_head};
    use crate::test_fixtures::temp_dir;

    #[test]
    fn a_photoshop_file() {
        // 2 x 2 pixels, colour by colour.
        let mut file = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x02\0\0\0\x02\0\x08\0\x03".to_vec();
        file.extend([0; 12]);
        file.extend([0, 0]);
        file.extend([255, 0, 0, 10, 0, 255, 0, 20, 0, 0, 255, 30]);
        let path = temp_dir("layers").join("a.psd");
        std::fs::write(&path, file).unwrap();
        let loaded = load_image(&path).unwrap();
        assert_eq!(loaded.format.to_string(), "PSD");
        assert_eq!(loaded.image.as_bytes(), [255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30]);
        let head = read_head(&path).unwrap();
        assert_eq!((head.width, head.height), (2, 2));
    }
}
