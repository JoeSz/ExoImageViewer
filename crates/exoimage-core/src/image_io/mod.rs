// Reading and writing image files.

mod anim;
mod anim_write;
mod details;
mod exif_fields;
mod exif_write;
mod heic;
mod iptc;
mod jxl;
mod layers;
mod load;
pub mod meta_edit;
mod metadata;
mod notes;
mod opened;
mod resolution;
mod save;
mod svg;
mod xmp;

pub use anim::{animation_info, read_frames, time_on_screen, AnimationFrame, AnimationInfo, FrameReader};
pub use anim_write::{AnimationFormat, AnimationOptions, AnimationWriter};
pub use details::{clean_file, read_details, write_details, DetailsError};
pub use exif_fields::{moved, Shown};
pub use layers::{can_read_layers, read_layers_with, LayeredFile, LayeredKind, LayersReader};
pub use load::{
    jpeg_colours, load_data, load_image, more_pictures, read_head, special_format, FileFormat, ImageHead,
    LoadError, LoadedImage, Origin, MAX_PIXELS,
};
pub use meta_edit::{edit_metadata, jpeg_extras, Clean, JpegExtras, MetaEdit, MetaError};
pub use metadata::{
    embed_metadata, exif_orientation, exif_with_orientation_1, read_exif, read_metadata, Metadata,
};
pub use notes::{
    clean_tag, is_ai_tag, place, read_notes, read_seen, shown_tag, write_notes, Notes, NotesEdit, Place,
    Seen, Translation,
};
pub(crate) use opened::in_memory;
pub use opened::{read_about, with_content, About};
pub use resolution::set_dpi;
pub use save::{
    copy_atomic, encode, encode_with_metadata, format_for_path, save_image, save_image_with_progress,
    write_atomic, write_atomic_from, PngLevel, SaveError, SaveOptions,
};
pub use svg::SvgImage;
