// The message window of the starter: drawn pixel by pixel and shown through X11 (Wayland desktops have it, too, through
// XWayland), so it needs nothing that could be missing.

use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, PropMode, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

use super::Help;

const WIDTH: f32 = 620.0;
const MARGIN: f32 = 22.0;
const ESCAPE: u8 = 9;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Install,
    Copy,
    Close,
}

struct Button {
    action: Action,
    /// left, top, width, height
    area: [f32; 4],
}

/// Shows the message until it is closed. True: the missing libraries were installed.
pub fn show(help: &Help) -> Result<bool, Box<dyn std::error::Error>> {
    let font = system_font().ok_or("no font")?;
    let (connection, number) = x11rb::connect(None)?;
    let screen = &connection.setup().roots[number];
    if !matches!(screen.root_depth, 24 | 32) {
        return Err("unusual screen".into());
    }
    let scale = x11rb::resource_manager::new_from_default(&connection)
        .ok()
        .and_then(|settings| settings.get_value::<f32>("Xft.dpi", "").ok().flatten())
        .map_or(1.0, |dpi| (dpi / 96.0).clamp(1.0, 4.0));
    let mut note = "";
    let (mut picture, buttons) = draw(help, note, &font, scale).ok_or("no picture")?;
    let (width, height) = (picture.width() as u16, picture.height() as u16);

    let window = connection.generate_id()?;
    let place = |all: u16, own: u16| (i32::from(all) - i32::from(own)).max(0) as i16 / 2;
    connection.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        window,
        screen.root,
        place(screen.width_in_pixels, width),
        place(screen.height_in_pixels, height),
        width,
        height,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new()
            .background_pixel(0x00ef_f0f1)
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_RELEASE | EventMask::KEY_PRESS),
    )?;
    let atom = |name: &str| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(connection.intern_atom(false, name.as_bytes())?.reply()?.atom)
    };
    let (protocols, close, text) = (atom("WM_PROTOCOLS")?, atom("WM_DELETE_WINDOW")?, atom("UTF8_STRING")?);
    connection.change_property32(PropMode::REPLACE, window, protocols, AtomEnum::ATOM, &[close])?;
    connection.change_property8(
        PropMode::REPLACE,
        window,
        atom("_NET_WM_NAME")?,
        text,
        help.title.as_bytes(),
    )?;
    connection.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        b"exoimageviewer\0exoimageviewer\0",
    )?;
    let context = connection.generate_id()?;
    connection.create_gc(context, window, &CreateGCAux::new())?;
    connection.map_window(window)?;
    connection.flush()?;

    let paint = |picture: &Pixmap| -> Result<(), Box<dyn std::error::Error>> {
        // In strips: a request has a largest size.
        const ROWS: usize = 64;
        let row = usize::from(width) * 4;
        for (index, strip) in picture.data().chunks(row * ROWS).enumerate() {
            // RGBA -> BGRX
            let pixels: Vec<u8> =
                strip.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 0]).collect();
            connection.put_image(
                ImageFormat::Z_PIXMAP,
                window,
                context,
                width,
                (strip.len() / row) as u16,
                0,
                (index * ROWS) as i16,
                0,
                screen.root_depth,
                &pixels,
            )?;
        }
        connection.flush()?;
        Ok(())
    };
    // The copied text is there as long as this lives.
    let mut clipboard = arboard::Clipboard::new().ok();
    loop {
        let action = match connection.wait_for_event()? {
            Event::Expose(_) => {
                paint(&picture)?;
                continue;
            }
            Event::ClientMessage(message) if message.data.as_data32()[0] == close => Action::Close,
            Event::KeyPress(key) if key.detail == ESCAPE => Action::Close,
            Event::ButtonRelease(press) if press.detail == 1 => {
                match hit(&buttons, f32::from(press.event_x), f32::from(press.event_y)) {
                    Some(action) => action,
                    None => continue,
                }
            }
            _ => continue,
        };
        note = match action {
            Action::Close => return Ok(false),
            Action::Copy => {
                let copied = clipboard
                    .as_mut()
                    .is_some_and(|clipboard| clipboard.set_text(help.command_line()).is_ok());
                if copied {
                    help.language.pick(
                        "A vágólapon van: illeszd be egy terminálba.",
                        "In der Zwischenablage: Fügen Sie ihn in ein Terminal ein.",
                        "On the clipboard: paste it into a terminal.",
                    )
                } else {
                    help.language.pick("Nem sikerült.", "Fehlgeschlagen.", "This did not work.")
                }
            }
            Action::Install => {
                let wait = help.language.pick("Telepítés …", "Installation läuft …", "Installing …");
                if let Some((waiting, _)) = draw(help, wait, &font, scale) {
                    paint(&waiting)?;
                }
                if help.install(false) {
                    return Ok(true);
                }
                help.language.pick(
                    "A telepítés nem sikerült. Próbáld a paranccsal egy terminálban.",
                    "Die Installation ist fehlgeschlagen. Versuchen Sie es mit dem Befehl im Terminal.",
                    "The installation failed. Try the command in a terminal.",
                )
            }
        };
        if let Some((new, _)) = draw(help, note, &font, scale) {
            picture = new;
            paint(&picture)?;
        }
    }
}

fn hit(buttons: &[Button], x: f32, y: f32) -> Option<Action> {
    let inside = |[left, top, width, height]: [f32; 4]| {
        (left..left + width).contains(&x) && (top..top + height).contains(&y)
    };
    buttons.iter().find(|button| inside(button.area)).map(|button| button.action)
}

/// A font with ordinary letters, found without fontconfig (that may be what is missing).
fn system_font() -> Option<FontVec> {
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    let families = [
        "Noto Sans",
        "Adwaita Sans",
        "Inter",
        "Cantarell",
        "DejaVu Sans",
        "Liberation Sans",
        "Ubuntu",
        "Roboto",
    ]
    .map(fontdb::Family::Name);
    let wanted = fontdb::Query { families: &families, ..fontdb::Query::default() };
    let usable = |id| {
        let font = fonts
            .with_face_data(id, |data, index| FontVec::try_from_vec_and_index(data.to_vec(), index).ok());
        // It has to know the letters of all three languages.
        font.flatten().filter(|font| ['a', 'ő', 'ß'].iter().all(|c| font.glyph_id(*c).0 != 0))
    };
    fonts.query(&wanted).and_then(usable).or_else(|| {
        let plain = |face: &&fontdb::FaceInfo| {
            face.style == fontdb::Style::Normal && face.weight == fontdb::Weight::NORMAL && !face.monospaced
        };
        fonts.faces().filter(plain).take(200).find_map(|face| usable(face.id))
    })
}

/// The whole window as a picture, always of the same size for the same help (`note`: a line above the buttons).
fn draw(help: &Help, note: &str, font: &FontVec, scale: f32) -> Option<(Pixmap, Vec<Button>)> {
    let inner = WIDTH - 2.0 * MARGIN;
    let pen = Pen { font, scale };
    // Every line with its place first, so the height is known.
    let mut lines: Vec<(f32, f32, String, f32, u32)> = Vec::new();
    let mut y = MARGIN;
    for line in pen.wrap(help.title, 20.0, inner - 48.0) {
        lines.push((MARGIN + 48.0, y + 5.0, line, 20.0, 0x0023_2629));
        y += 28.0;
    }
    y += 18.0;
    for paragraph in &help.text {
        for line in pen.wrap(paragraph, 14.0, inner) {
            lines.push((MARGIN, y, line, 14.0, 0x0023_2629));
            y += 20.0;
        }
        y += 8.0;
    }
    let mut frame = None;
    let command = help.command_line();
    if !command.is_empty() {
        let top = y;
        y += 9.0;
        for line in pen.wrap(&command, 13.0, inner - 24.0) {
            lines.push((MARGIN + 12.0, y, line, 13.0, 0x00fc_fcfc));
            y += 19.0;
        }
        y += 9.0;
        frame = Some([MARGIN, top, inner, y - top]);
        y += 10.0;
    }
    lines.push((MARGIN, y, note.to_string(), 13.0, 0x0029_80b9));
    y += 28.0;
    let height = y + 34.0 + MARGIN;

    let mut picture = Pixmap::new((WIDTH * scale) as u32, (height * scale) as u32)?;
    picture.fill(color(0x00ef_f0f1));
    // The sign: a red circle with a white exclamation mark.
    pen.shape(&mut picture, 0x00da_4453, |path| path.push_circle(MARGIN + 17.0, MARGIN + 17.0, 17.0));
    pen.shape(&mut picture, 0x00ff_ffff, |path| {
        path.push_circle(MARGIN + 17.0, MARGIN + 26.0, 2.4);
        path.push_rect(Rect::from_xywh(MARGIN + 15.0, MARGIN + 7.0, 4.0, 14.0).expect("a real size"));
    });
    if let Some(area) = frame {
        pen.rounded(&mut picture, area, 0x0031_363b);
    }
    for (x, y, text, size, ink) in &lines {
        pen.text(&mut picture, text, *x, *y, *size, *ink);
    }

    let language = help.language;
    let mut wanted = vec![(Action::Close, language.pick("Bezárás", "Schließen", "Close"))];
    if !command.is_empty() {
        wanted.push((Action::Copy, language.pick("Parancs másolása", "Befehl kopieren", "Copy the command")));
        wanted.push((Action::Install, language.pick("Telepítés", "Installieren", "Install")));
    }
    // From right to left.
    let mut right = WIDTH - MARGIN;
    let mut buttons = Vec::new();
    for (action, label) in wanted {
        let text_width = pen.width(label, 14.0);
        let area = [right - text_width - 32.0, y, text_width + 32.0, 34.0];
        let main = action == Action::Install;
        pen.rounded(&mut picture, area, if main { 0x003d_aee9 } else { 0x00bc_c0c4 });
        if !main {
            pen.rounded(
                &mut picture,
                [area[0] + 1.0, area[1] + 1.0, area[2] - 2.0, area[3] - 2.0],
                0x00fc_fcfc,
            );
        }
        let ink = if main { 0x00ff_ffff } else { 0x0023_2629 };
        pen.text(&mut picture, label, area[0] + 16.0, area[1] + 8.0, 14.0, ink);
        right = area[0] - 10.0;
        buttons.push(Button { action, area: area.map(|value| value * scale) });
    }
    Some((picture, buttons))
}

fn color(rgb: u32) -> Color {
    let [_, red, green, blue] = rgb.to_be_bytes();
    Color::from_rgba8(red, green, blue, 255)
}

/// Draws in the units of a screen without scaling.
struct Pen<'a> {
    font: &'a FontVec,
    scale: f32,
}

impl Pen<'_> {
    fn shape(&self, picture: &mut Pixmap, rgb: u32, add: impl FnOnce(&mut PathBuilder)) {
        let mut path = PathBuilder::new();
        add(&mut path);
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color(color(rgb));
        if let Some(path) = path.finish() {
            let size = Transform::from_scale(self.scale, self.scale);
            picture.fill_path(&path, &paint, FillRule::Winding, size, None);
        }
    }

    fn rounded(&self, picture: &mut Pixmap, [x, y, width, height]: [f32; 4], rgb: u32) {
        const R: f32 = 4.0;
        self.shape(picture, rgb, |path| {
            let (right, bottom) = (x + width, y + height);
            path.move_to(x + R, y);
            path.line_to(right - R, y);
            path.quad_to(right, y, right, y + R);
            path.line_to(right, bottom - R);
            path.quad_to(right, bottom, right - R, bottom);
            path.line_to(x + R, bottom);
            path.quad_to(x, bottom, x, bottom - R);
            path.line_to(x, y + R);
            path.quad_to(x, y, x + R, y);
            path.close();
        });
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let font = self.font.as_scaled(PxScale::from(size * 1.25));
        text.chars().map(|c| font.h_advance(font.glyph_id(c))).sum()
    }

    /// Lines not wider than `width`; a word that is longer than a line (an address) is broken.
    fn wrap(&self, text: &str, size: f32, width: f32) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in text.split_inclusive([' ', '\n']) {
            let line = lines.last_mut().expect("never empty");
            if !line.is_empty() && self.width(&format!("{line}{}", word.trim_end()), size) > width {
                lines.push(String::new());
            }
            for c in word.trim_end_matches('\n').chars() {
                let line = lines.last_mut().expect("never empty");
                if c != ' ' && !line.is_empty() && self.width(&format!("{line}{c}"), size) > width {
                    lines.push(String::new());
                }
                lines.last_mut().expect("never empty").push(c);
            }
            if word.ends_with('\n') {
                lines.push(String::new());
            }
        }
        lines
    }

    /// `y` is the upper edge of the line.
    fn text(&self, picture: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, rgb: u32) {
        let font = self.font.as_scaled(PxScale::from(size * 1.25 * self.scale));
        let ink = color(rgb).to_color_u8();
        let (width, height) = (picture.width() as i32, picture.height() as i32);
        let baseline = (y * self.scale + font.ascent()).round();
        let mut x = x * self.scale;
        for c in text.chars() {
            let id = font.glyph_id(c);
            let glyph = id.with_scale_and_position(font.scale(), point(x, baseline));
            x += font.h_advance(id);
            let Some(outline) = self.font.outline_glyph(glyph) else { continue };
            let corner = outline.px_bounds().min;
            outline.draw(|dx, dy, cover| {
                let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
                if !(0..width).contains(&px) || !(0..height).contains(&py) {
                    return;
                }
                let at = (py * width + px) as usize * 4;
                let pixel = &mut picture.data_mut()[at..at + 3];
                for (value, new) in pixel.iter_mut().zip([ink.red(), ink.green(), ink.blue()]) {
                    let mixed = f32::from(*value) + (f32::from(new) - f32::from(*value)) * cover.min(1.0);
                    *value = mixed.round() as u8;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Language, Problem};
    use super::*;

    #[test]
    fn message_window() {
        // A build machine without any fonts cannot draw it.
        let Some(font) = system_font() else { return };
        let missing = ["libQt6Core.so.6", "libQt6Gui.so.6", "libQt6Widgets.so.6", "libturbojpeg.so.0"];
        let problem = Problem::Missing(missing.map(str::to_string).to_vec());
        for (locale, manager, scale) in [("hu", "pacman", 1.0), ("de", "dnf", 1.5), ("en", "emerge", 1.0)] {
            let help = Help::new(&problem, Language::of(locale), &|name| name == manager, &|_| true);
            let (picture, buttons) = draw(&help, "", &font, scale).unwrap();
            // With a note it keeps its size.
            let noted = draw(&help, "note", &font, scale).unwrap().0;
            assert_eq!((picture.width(), picture.height()), (noted.width(), noted.height()));
            assert_eq!(buttons.len(), if manager == "emerge" { 1 } else { 3 });
            for button in &buttons {
                let [left, top, width, height] = button.area;
                assert!(left > 0.0 && top + height < picture.height() as f32);
                assert_eq!(hit(&buttons, left + width / 2.0, top + height / 2.0), Some(button.action));
            }
            assert_eq!(hit(&buttons, 5.0, 5.0), None);
            let pen = Pen { font: &font, scale };
            for line in help.text.iter().flat_map(|text| pen.wrap(text, 14.0, 300.0)) {
                assert!(pen.width(line.trim_end(), 14.0) <= 300.0, "{line}");
            }
            // To look at: STARTER_PICTURES=folder cargo test message_window
            if let Some(folder) = std::env::var_os("STARTER_PICTURES") {
                let (width, height) = (picture.width(), picture.height());
                let image = image::RgbaImage::from_raw(width, height, picture.data().to_vec()).unwrap();
                image.save(std::path::Path::new(&folder).join(format!("{locale}.png"))).unwrap();
            }
        }
    }
}
