// Noise and the blocks of strongly compressed JPEG files, with SCUNet: it was trained with pictures that were damaged in many
// ways at once, and gives back the clean one in the same size.

use crate::engine::{Engine, Network};
use crate::tiles::{Cut, Picture};
use crate::upscale::write;
use crate::{say, Stop, Talk};

const MODEL: Network = Network { file: "scunet_color_real_psnr.onnx", memory: 0, graphics: true };
const BORDER: usize = 16;

/// `share`: how much of the answer is taken; the rest stays as it was, so a little grain is left.
pub fn run(engine: &mut Engine, talk: &mut Talk, picture: &Picture, share: f32) -> Result<(), Stop> {
    let (width, height, channels) = (picture.width, picture.height, picture.channels);
    let room = talk.room(width, height, channels)?;
    // SAFETY: the viewer reads it only after "done".
    let target = unsafe { room.bytes_mut(0, width * height * channels) };
    // (How see-through it is does not change.)
    target.copy_from_slice(picture.bytes);
    let cut = Cut { side: 256, border: BORDER };
    let tiles = cut.tiles(width, height);
    let (mut input, mut output) = (Vec::new(), Vec::new());
    for (number, tile) in tiles.iter().enumerate() {
        cut.read(picture, *tile, &mut input);
        let size = [1, 3, cut.side, cut.side];
        let shape = engine.run(MODEL, &[(size, &input)], &mut output)?;
        if shape != size {
            return Err(Stop::Failed(format!("{}: {shape:?}", MODEL.file)));
        }
        output.iter_mut().zip(&input).for_each(|(new, old)| *new = old + (*new - old) * share);
        write(&output, cut, *tile, (1, 1), target, (width, channels));
        talk.progress((number + 1) as f32 / tiles.len() as f32)?;
    }
    say(&["used", if engine.is_on_graphics() { "graphics" } else { "processor" }, engine.refusal()]);
    Ok(())
}
