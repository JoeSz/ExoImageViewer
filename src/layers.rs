// Pictures of Photoshop, Krita, OpenRaster and GIMP: a plugin with a [pictures] part reads them (docs/plugins.md). Everything that loads
// a picture goes through exoimage_core::image_io, which asks here.

use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};

use crate::filetypes::usual_ending;
use crate::image_io::{read_layers_with, LayeredFile, LoadError};
use crate::plugins::{read_picture, Plugin, Problem};

/// The endings that only the plugin reads.
const ENDINGS: [&str; 5] = ["psd", "psb", "kra", "ora", "xcf"];

static PLUGIN: RwLock<Option<Arc<Plugin>>> = RwLock::new(None);

/// The plugin that is switched on. True: that is another one than before.
pub fn use_plugin(plugin: Option<&Plugin>) -> bool {
    let mut now = PLUGIN.write().unwrap_or_else(PoisonError::into_inner);
    if now.as_deref() == plugin {
        return false;
    }
    *now = plugin.cloned().map(Arc::new);
    read_layers_with(now.clone().map(|plugin| -> Arc<crate::image_io::LayersReader> {
        Arc::new(move |file: LayeredFile| read_picture(&plugin, file).map_err(problem))
    }));
    true
}

fn problem(problem: Problem) -> LoadError {
    match problem {
        Problem::TooLarge(width, height) => LoadError::TooLarge { width, height },
        Problem::Said(why) => LoadError::Decode(why),
        other => LoadError::Decode(format!("{other:?}")),
    }
}

/// True for a file (by its name) whose plugin is not there: it is left out of the folder.
pub fn is_missing(path: &Path) -> bool {
    usual_ending(path).is_some_and(|ending| ENDINGS.contains(&ending.as_str()))
        && PLUGIN.read().unwrap_or_else(PoisonError::into_inner).is_none()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::image_io::{load_data, load_image, Origin};
    use crate::test_fixtures::temp_dir;

    /// 2 x 2 pixels, colour by colour, with a profile.
    fn photoshop(depth: u16) -> Vec<u8> {
        let icc = exoimage_core::colour::adobe_rgb().unwrap();
        let mut file = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x02\0\0\0\x02".to_vec();
        file.extend(depth.to_be_bytes());
        file.extend([0, 3, 0, 0, 0, 0]);
        let padding = icc.len() % 2;
        file.extend((12 + icc.len() as u32 + padding as u32).to_be_bytes());
        file.extend(b"8BIM\x04\x0F\0\0");
        file.extend((icc.len() as u32).to_be_bytes());
        file.extend(&*icc);
        file.resize(file.len() + padding, 0);
        file.extend([0; 6]);
        for value in [255u8, 0, 0, 10, 0, 255, 0, 20, 0, 0, 255, 30] {
            file.extend(std::iter::repeat_n(value, usize::from(depth / 8)));
        }
        file
    }

    #[test]
    fn the_plugin_reads_them() {
        let Some(plugin) = crate::plugins::tests::built("layered-pictures", "the_plugin_reads_them") else {
            return;
        };
        let dir = temp_dir("layered");
        let path = dir.join("a.psd");
        std::fs::write(&path, photoshop(8)).unwrap();
        use_plugin(None);
        assert!(is_missing(&path) && !is_missing(Path::new("a.png")));
        assert!(matches!(load_image(&path), Err(LoadError::NoPlugin)));
        assert!(use_plugin(Some(&plugin)) && !use_plugin(Some(&plugin)));
        assert!(!is_missing(&path));
        let loaded = load_image(&path).unwrap();
        assert_eq!(loaded.image.as_bytes(), [255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30]);
        assert!(loaded.colours.is_some(), "its profile came along");
        // 16 bits stay 16 bits, and a file that is only in the memory works, too.
        let origin =
            Origin { path: "b.psd.age".into(), size: 1, modified: std::time::SystemTime::UNIX_EPOCH };
        let deep = load_data(photoshop(16), Path::new("b.psd"), origin).unwrap();
        assert_eq!(deep.image.as_rgb16().unwrap().get_pixel(1, 1).0, [2570, 5140, 7710]);
        std::fs::write(&path, &photoshop(8)[..585]).unwrap();
        assert!(matches!(load_image(&path), Err(LoadError::Decode(_))));
        use_plugin(None);
        crate::plugins::end_kept(|_| false);
    }
}
