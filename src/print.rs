// Printing (round 2, task 18): where the image goes on the paper, a one-page PDF of it, and the system's print
// dialog. Linux: the XDG print portal (KDE shows its own print dialog, then prints the PDF we hand over). Windows:
// the Windows print dialog and GDI (no PDF). "Quick print": straight to the default printer, without a dialog
// (Linux / macOS: the CUPS `lp` command, the only way to reach the print queue without a dialog; Windows: GDI).
//
// The PDF is written here by hand (one page, one picture, Flate-compressed RGB): about a hundred lines instead of
// a PDF library with many dependencies.

// Not every function is used on every system (the portal only on Linux, GDI only on Windows).
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

/// How the image is laid on the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrintFit {
    /// The size the image's DPI gives (made smaller when it does not fit on the paper).
    OriginalSize,
    /// As large as fits inside the margins, nothing cut off.
    #[default]
    FitPage,
    /// Covers the whole printable area; what sticks out is cut off.
    FillPage,
}

/// All fit choices in the order of the dialog's drop-down list.
pub const ALL_FITS: [PrintFit; 3] = [PrintFit::OriginalSize, PrintFit::FitPage, PrintFit::FillPage];

/// The paper, in millimetres, already turned to the chosen orientation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width_mm: f64,
    pub height_mm: f64,
    pub margin_left_mm: f64,
    pub margin_top_mm: f64,
    pub margin_right_mm: f64,
    pub margin_bottom_mm: f64,
}

impl PageSetup {
    pub fn new(width_mm: f64, height_mm: f64, margin_mm: f64) -> Self {
        PageSetup {
            width_mm,
            height_mm,
            margin_left_mm: margin_mm,
            margin_top_mm: margin_mm,
            margin_right_mm: margin_mm,
            margin_bottom_mm: margin_mm,
        }
    }

    pub fn a4(margin_mm: f64) -> Self {
        Self::new(210.0, 297.0, margin_mm)
    }

    pub fn letter(margin_mm: f64) -> Self {
        Self::new(215.9, 279.4, margin_mm)
    }

    /// The same paper turned by 90 degrees (landscape <-> portrait).
    pub fn turned(self) -> Self {
        PageSetup {
            width_mm: self.height_mm,
            height_mm: self.width_mm,
            margin_left_mm: self.margin_bottom_mm,
            margin_top_mm: self.margin_left_mm,
            margin_right_mm: self.margin_top_mm,
            margin_bottom_mm: self.margin_right_mm,
        }
    }
}

/// Where the image lands: the rectangle on the paper (mm, from the top left corner of the paper) and the part of the
/// image printed in it (pixels: x, y, width, height; the whole image except with `FillPage`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x_mm: f64,
    pub y_mm: f64,
    pub w_mm: f64,
    pub h_mm: f64,
    pub crop: (u32, u32, u32, u32),
}

/// The image on the paper: centred in the area inside the margins. `dpi` only matters for `OriginalSize`.
pub fn image_rect_on_page(img_w: u32, img_h: u32, dpi: f64, page: &PageSetup, fit: PrintFit) -> Placement {
    let img_w = img_w.max(1);
    let img_h = img_h.max(1);
    let area_x = page.margin_left_mm;
    let area_y = page.margin_top_mm;
    let area_w = (page.width_mm - page.margin_left_mm - page.margin_right_mm).max(1.0);
    let area_h = (page.height_mm - page.margin_top_mm - page.margin_bottom_mm).max(1.0);
    let centred = |w: f64, h: f64, crop| Placement {
        x_mm: area_x + (area_w - w) / 2.0,
        y_mm: area_y + (area_h - h) / 2.0,
        w_mm: w,
        h_mm: h,
        crop,
    };
    let whole = (0, 0, img_w, img_h);
    match fit {
        PrintFit::OriginalSize => {
            let dpi = if dpi > 0.0 { dpi } else { DEFAULT_DPI };
            let w = img_w as f64 / dpi * 25.4;
            let h = img_h as f64 / dpi * 25.4;
            // Too large for the paper: made smaller, never cut.
            let scale = (area_w / w).min(area_h / h).min(1.0);
            centred(w * scale, h * scale, whole)
        }
        PrintFit::FitPage => {
            let scale = (area_w / img_w as f64).min(area_h / img_h as f64);
            centred(img_w as f64 * scale, img_h as f64 * scale, whole)
        }
        PrintFit::FillPage => {
            // The part of the image with the area's aspect ratio, from the middle.
            let area_aspect = area_w / area_h;
            let (crop_w, crop_h) = if img_w as f64 / img_h as f64 > area_aspect {
                (((img_h as f64 * area_aspect).round() as u32).clamp(1, img_w), img_h)
            } else {
                (img_w, ((img_w as f64 / area_aspect).round() as u32).clamp(1, img_h))
            };
            centred(area_w, area_h, ((img_w - crop_w) / 2, (img_h - crop_h) / 2, crop_w, crop_h))
        }
    }
}

/// The DPI used when the file names none (Windows' screen DPI; screenshots have none).
pub const DEFAULT_DPI: f64 = 96.0;

/// The image's own resolution from its file: EXIF XResolution, else the JPEG JFIF header, else the PNG pHYs block.
/// None when the file names none (or only an aspect ratio).
pub fn file_dpi(path: &Path) -> Option<f64> {
    if let Some(dpi) = exif_dpi(path) {
        return Some(dpi);
    }
    let mut head = vec![0u8; 64 * 1024];
    let mut file = std::fs::File::open(path).ok()?;
    let n = std::io::Read::read(&mut file, &mut head).ok()?;
    head.truncate(n);
    jfif_dpi(&head).or_else(|| png_dpi(&head))
}

fn exif_dpi(path: &Path) -> Option<f64> {
    use exif::{In, Tag, Value};
    let exif = crate::image_io::read_exif(path)?;
    let x = match &exif.get_field(Tag::XResolution, In::PRIMARY)?.value {
        Value::Rational(v) => v.first()?.to_f64(),
        _ => return None,
    };
    // 2 = inch (the default), 3 = centimetre.
    let unit =
        exif.get_field(Tag::ResolutionUnit, In::PRIMARY).and_then(|f| f.value.get_uint(0)).unwrap_or(2);
    let dpi = match unit {
        3 => x * 2.54,
        2 => x,
        _ => return None,
    };
    (dpi >= 1.0).then_some(dpi)
}

/// JPEG: the density in the APP0 "JFIF" block (units 1 = per inch, 2 = per cm, 0 = aspect only).
fn jfif_dpi(data: &[u8]) -> Option<f64> {
    if !data.starts_with(&[0xFF, 0xD8, 0xFF, 0xE0]) || data.get(6..11)? != b"JFIF\0" {
        return None;
    }
    let units = *data.get(13)?;
    let x = u16::from_be_bytes([*data.get(14)?, *data.get(15)?]) as f64;
    match units {
        1 if x >= 1.0 => Some(x),
        2 if x >= 1.0 => Some(x * 2.54),
        _ => None,
    }
}

/// PNG: the pHYs block (pixels per metre, unit 1 = metre), before the image data.
fn png_dpi(data: &[u8]) -> Option<f64> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut pos = 8;
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &data[pos + 4..pos + 8];
        if kind == b"pHYs" {
            let body = data.get(pos + 8..pos + 8 + 9)?;
            let per_metre = u32::from_be_bytes(body[0..4].try_into().ok()?) as f64;
            return (body[8] == 1 && per_metre > 0.0).then(|| (per_metre * 0.0254 * 10.0).round() / 10.0);
        }
        if kind == b"IDAT" {
            return None;
        }
        pos += 12 + len;
    }
    None
}

/// A paper to choose, in portrait.
#[derive(Debug, PartialEq)]
pub struct Paper {
    /// Kept in the settings; also the name of the printer drivers (PPD).
    pub key: &'static str,
    pub name: &'static str,
    /// "iso_a4_210x297mm": the name for CUPS and the portal.
    media: &'static str,
    /// DMPAPER_…; 0 = only by its size.
    #[cfg_attr(not(windows), allow(dead_code))]
    windows: i16,
    width_mm: f64,
    height_mm: f64,
}

#[rustfmt::skip]
pub const PAPERS: [Paper; 9] = [
    Paper { key: "A4", name: "A4", media: "iso_a4_210x297mm", windows: 9, width_mm: 210.0, height_mm: 297.0 },
    Paper { key: "A3", name: "A3", media: "iso_a3_297x420mm", windows: 8, width_mm: 297.0, height_mm: 420.0 },
    Paper { key: "A5", name: "A5", media: "iso_a5_148x210mm", windows: 11, width_mm: 148.0, height_mm: 210.0 },
    Paper { key: "A6", name: "A6", media: "iso_a6_105x148mm", windows: 70, width_mm: 105.0, height_mm: 148.0 },
    Paper { key: "Letter", name: "Letter", media: "na_letter_8.5x11in", windows: 1, width_mm: 215.9, height_mm: 279.4 },
    Paper { key: "Legal", name: "Legal", media: "na_legal_8.5x14in", windows: 5, width_mm: 215.9, height_mm: 355.6 },
    Paper { key: "Tabloid", name: "Tabloid", media: "na_ledger_11x17in", windows: 3, width_mm: 279.4, height_mm: 431.8 },
    Paper { key: "100x150mm", name: "10 × 15 cm", media: "om_small-photo_100x150mm", windows: 0, width_mm: 100.0, height_mm: 150.0 },
    Paper { key: "130x180mm", name: "13 × 18 cm", media: "om_medium-photo_130x180mm", windows: 0, width_mm: 130.0, height_mm: 180.0 },
];

/// What is set in the print dialog.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub dpi: f64,
    pub fit: PrintFit,
    pub landscape: bool,
    /// None: what the printer has set.
    pub paper: Option<&'static Paper>,
}

impl Layout {
    /// The paper as it lies, with 5 mm margins.
    pub fn page(&self) -> PageSetup {
        let page = match self.paper {
            Some(paper) => PageSetup::new(paper.width_mm, paper.height_mm, 5.0),
            None => system_paper(),
        };
        if self.landscape {
            page.turned()
        } else {
            page
        }
    }
}

/// The paper set for the default printer, as `ask_system_paper` found it last (width and height in portrait).
static SYSTEM_PAPER: std::sync::Mutex<Option<(f64, f64)>> = std::sync::Mutex::new(None);

/// The paper set for the default printer; until that is known the region's (A4 / Letter).
pub fn system_paper() -> PageSetup {
    let known = *SYSTEM_PAPER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match known {
        Some((width, height)) => PageSetup::new(width, height, 5.0),
        None => default_paper(&sys_locale::get_locale().unwrap_or_default(), 5.0),
    }
}

/// Asks the system which paper is set. It may take a moment (the printer may be in the network): not on the UI thread.
pub fn ask_system_paper() {
    if let Some((width, height)) = asked_paper().filter(|(w, h)| *w > 20.0 && *h > 20.0) {
        *SYSTEM_PAPER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some((width.min(height), width.max(height)));
    }
}

#[cfg(not(windows))]
fn asked_paper() -> Option<(f64, f64)> {
    let said = |program: &str, args: &[&str]| {
        let output =
            std::process::Command::new(program).args(args).stderr(std::process::Stdio::null()).output();
        output.ok().map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
    };
    // The default printer, then the paper of the system, then the one of the region.
    said("lpoptions", &["-l"])
        .and_then(|text| paper_of_printer(&text))
        .or_else(|| paper_by_name(std::fs::read_to_string("/etc/papersize").ok()?.lines().next()?))
        .or_else(|| paper_of_locale(&said("locale", &["-k", "LC_PAPER"])?))
}

#[cfg(windows)]
fn asked_paper() -> Option<(f64, f64)> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteDC, GetDeviceCaps, LOGPIXELSX, LOGPIXELSY, PHYSICALHEIGHT, PHYSICALWIDTH,
    };
    use windows_sys::Win32::UI::Controls::Dialogs::{PrintDlgW, PD_RETURNDEFAULT, PD_RETURNIC, PRINTDLGW};
    // SAFETY: the default printer's information (no window is shown); every handle is freed.
    unsafe {
        let mut dialog: PRINTDLGW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        dialog.Flags = PD_RETURNDEFAULT | PD_RETURNIC;
        let found = PrintDlgW(&mut dialog) != 0 && !dialog.hDC.is_null();
        for handle in [dialog.hDevMode, dialog.hDevNames] {
            if !handle.is_null() {
                GlobalFree(handle);
            }
        }
        found.then(|| {
            let mm = |size: u32, per_inch: u32| {
                let caps = |index: u32| f64::from(GetDeviceCaps(dialog.hDC, index as i32));
                caps(size) / caps(per_inch).max(1.0) * 25.4
            };
            let size = (mm(PHYSICALWIDTH, LOGPIXELSX), mm(PHYSICALHEIGHT, LOGPIXELSY));
            DeleteDC(dialog.hDC);
            size
        })
    }
}

/// `lpoptions -l`: "PageSize/Media Size: A3 *A4 A5 Letter", the star is on the one that is set.
fn paper_of_printer(text: &str) -> Option<(f64, f64)> {
    let line = text.lines().find(|line| {
        let key = line.split(['/', ':']).next().unwrap_or_default();
        ["pagesize", "media"].contains(&key.to_ascii_lowercase().as_str())
    })?;
    paper_by_name(line.split_whitespace().find_map(|word| word.strip_prefix('*'))?)
}

/// "A4", "letter", "A4.Borderless", "iso_a4_210x297mm"
fn paper_by_name(name: &str) -> Option<(f64, f64)> {
    let name = name.trim();
    let short = name.split('.').next().unwrap_or_default();
    PAPERS
        .iter()
        .find(|paper| paper.key.eq_ignore_ascii_case(short) || paper.media.eq_ignore_ascii_case(name))
        .map(|paper| (paper.width_mm, paper.height_mm))
}

/// `locale -k LC_PAPER`: "height=297", "width=210".
fn paper_of_locale(text: &str) -> Option<(f64, f64)> {
    let value =
        |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.trim().parse::<f64>().ok());
    // (A letter is rounded to 216 × 279 there.)
    let size = (value("width=")?, value("height=")?);
    let near =
        |paper: &&Paper| (paper.width_mm - size.0).abs() < 1.0 && (paper.height_mm - size.1).abs() < 1.0;
    Some(PAPERS.iter().find(near).map_or(size, |paper| (paper.width_mm, paper.height_mm)))
}

/// The paper of the system's region: Letter in North America and some Latin American countries, A4 elsewhere.
pub fn default_paper(locale: &str, margin_mm: f64) -> PageSetup {
    let region = locale.split(['-', '_', '.']).nth(1).unwrap_or("").to_ascii_uppercase();
    if ["US", "CA", "MX", "PH", "CO", "VE", "CL", "PR"].contains(&region.as_str()) {
        PageSetup::letter(margin_mm)
    } else {
        PageSetup::a4(margin_mm)
    }
}

/// "A4", or the size of a paper that is not in the list.
pub fn paper_name(page: &PageSetup) -> String {
    let (width, height) = (page.width_mm.min(page.height_mm), page.width_mm.max(page.height_mm));
    let near =
        |paper: &&Paper| (paper.width_mm - width).abs() < 1.5 && (paper.height_mm - height).abs() < 1.5;
    match PAPERS.iter().find(near) {
        Some(paper) => paper.name.to_string(),
        None => format!("{width:.0} × {height:.0} mm"),
    }
}

/// The part of the image to print, as RGB on white paper (transparent pixels become white).
fn rgb_on_white(img: &RgbaImage, crop: (u32, u32, u32, u32)) -> (u32, u32, Vec<u8>) {
    let (cx, cy, cw, ch) = crop;
    let cw = cw.min(img.width().saturating_sub(cx)).max(1);
    let ch = ch.min(img.height().saturating_sub(cy)).max(1);
    let mut out = Vec::with_capacity(cw as usize * ch as usize * 3);
    for y in cy..cy + ch {
        for x in cx..cx + cw {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let a = a as u32;
            for c in [r, g, b] {
                out.push(((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
            }
        }
    }
    (cw, ch, out)
}

/// A one-page PDF with the image on it, placed by `image_rect_on_page`.
pub fn make_pdf(img: &RgbaImage, dpi: f64, page: &PageSetup, fit: PrintFit) -> Result<Vec<u8>, String> {
    let place = image_rect_on_page(img.width(), img.height(), dpi, page, fit);
    let (w, h, rgb) = rgb_on_white(img, place.crop);
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&rgb).map_err(|e| e.to_string())?;
    let pixels = encoder.finish().map_err(|e| e.to_string())?;

    // PDF units are points (1/72 inch), measured from the bottom left corner.
    let pt = |mm: f64| mm / 25.4 * 72.0;
    let page_w = pt(page.width_mm);
    let page_h = pt(page.height_mm);
    let content = format!(
        "q {:.3} 0 0 {:.3} {:.3} {:.3} cm /Im0 Do Q\n",
        pt(place.w_mm),
        pt(place.h_mm),
        pt(place.x_mm),
        page_h - pt(place.y_mm) - pt(place.h_mm)
    );

    let mut pdf: Vec<u8> = Vec::with_capacity(pixels.len() + 1024);
    let mut offsets = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut object = |pdf: &mut Vec<u8>, body: &[u8]| {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    };
    object(&mut pdf, b"<< /Type /Catalog /Pages 2 0 R >>");
    object(&mut pdf, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    object(
        &mut pdf,
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w:.3} {page_h:.3}] \
             /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>"
        )
        .as_bytes(),
    );
    let mut picture = format!(
        "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
         /Filter /FlateDecode /Length {} >>\nstream\n",
        pixels.len()
    )
    .into_bytes();
    picture.extend_from_slice(&pixels);
    picture.extend_from_slice(b"\nendstream");
    object(&mut pdf, &picture);
    let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream.extend_from_slice(content.as_bytes());
    stream.extend_from_slice(b"endstream");
    object(&mut pdf, &stream);

    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for offset in &offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1)
            .as_bytes(),
    );
    Ok(pdf)
}

/// What came of a print request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintOutcome {
    Printed,
    Cancelled,
}

/// True when this system can print without a dialog (Windows always; elsewhere when `lp` is installed).
pub fn quick_print_available() -> bool {
    if cfg!(windows) {
        return true;
    }
    let Some(path) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&path).any(|dir| dir.join("lp").is_file())
}

/// Print with the system's print dialog (the user picks the printer there; paper and orientation are set
/// already, but can be changed).
#[cfg(target_os = "linux")]
pub fn print_with_dialog(img: &RgbaImage, layout: Layout, title: &str) -> Result<PrintOutcome, String> {
    portal_print(img, layout, title)
}

#[cfg(windows)]
pub fn print_with_dialog(img: &RgbaImage, layout: Layout, title: &str) -> Result<PrintOutcome, String> {
    gdi_print(img, layout, title, false)
}

/// macOS: no print dialog without AppKit: the PDF opens in Preview, which prints it (Cmd+P).
#[cfg(not(any(target_os = "linux", windows)))]
pub fn print_with_dialog(img: &RgbaImage, layout: Layout, title: &str) -> Result<PrintOutcome, String> {
    let pdf = make_pdf(img, layout.dpi, &layout.page(), layout.fit)?;
    let file = std::env::temp_dir().join(format!("exoimageviewer-print-{}.pdf", std::process::id()));
    std::fs::write(&file, pdf).map_err(|e| e.to_string())?;
    let _ = title;
    std::process::Command::new("open")
        .args(["-a", "Preview"])
        .arg(&file)
        .status()
        .map_err(|e| e.to_string())?;
    Ok(PrintOutcome::Printed)
}

/// Print on the default printer without a dialog.
#[cfg(windows)]
pub fn quick_print(img: &RgbaImage, layout: Layout, title: &str) -> Result<(), String> {
    gdi_print(img, layout, title, true).map(|_| ())
}

/// Print on the default printer without a dialog.
#[cfg(not(windows))]
pub fn quick_print(img: &RgbaImage, layout: Layout, title: &str) -> Result<(), String> {
    let pdf = make_pdf(img, layout.dpi, &layout.page(), layout.fit)?;
    // The PDF page has the right orientation already; CUPS turns it to the paper.
    let media = layout.paper.map(|paper| format!("media={}", paper.media));
    let mut child = std::process::Command::new("lp")
        .args(["-t", title])
        .args(media.iter().flat_map(|media| ["-o", media.as_str()]))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("lp: {e}"))?;
    child.stdin.take().ok_or("lp: no input")?.write_all(&pdf).map_err(|e| format!("lp: {e}"))?;
    let output = child.wait_with_output().map_err(|e| format!("lp: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("lp: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }
}

/// The paper from the portal's "page-setup" answer. Width / Height are the paper as it lies in the printer; the margins
/// belong to the portrait paper too (GTK keeps them so): both are turned to the orientation here.
pub fn page_from_portal(
    width: f64,
    height: f64,
    margins: (f64, f64, f64, f64), // top, bottom, left, right
    orientation: &str,
) -> PageSetup {
    let (top, bottom, left, right) = margins;
    let portrait = PageSetup {
        width_mm: width,
        height_mm: height,
        margin_left_mm: left,
        margin_top_mm: top,
        margin_right_mm: right,
        margin_bottom_mm: bottom,
    };
    match orientation {
        // Some desktops turn the size themselves.
        "landscape" | "reverse_landscape" if width > height => portrait,
        // Landscape: the paper turned to the left (its left edge becomes the top), like GTK.
        "landscape" => portrait.turned(),
        "reverse_landscape" => portrait.turned().turned().turned(),
        "reverse_portrait" => portrait.turned().turned(),
        _ => portrait,
    }
}

/// Linux: PreparePrint (the desktop's print dialog: printer, paper, orientation, copies) → the PDF for the chosen
/// paper → Print with the PDF as a file descriptor. The PDF is made only after the dialog: the paper is known then.
#[cfg(target_os = "linux")]
fn portal_print(img: &RgbaImage, layout: Layout, title: &str) -> Result<PrintOutcome, String> {
    print_through_portal((layout.landscape, layout.paper), title, |page| {
        // No paper in the answer: the chosen one.
        let page = page.unwrap_or_else(|| layout.page());
        let pdf = make_pdf(img, layout.dpi, &page, layout.fit)?;
        // In the runtime folder (RAM), removed at once: the open file stays readable through its descriptor.
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = dir.join(format!("exoimageviewer-print-{}.pdf", std::process::id()));
        std::fs::write(&path, &pdf).map_err(|e| e.to_string())?;
        let file = std::fs::File::open(&path);
        let _ = std::fs::remove_file(&path);
        file.map_err(|e| e.to_string())
    })
}

/// Prints a PDF file as it is, with the system's print dialog.
#[cfg(target_os = "linux")]
pub fn print_pdf(path: &Path, landscape: bool, title: &str) -> Result<PrintOutcome, String> {
    print_through_portal((landscape, None), title, |_| std::fs::File::open(path).map_err(|e| e.to_string()))
}

/// macOS: Preview prints it (Cmd+P).
#[cfg(not(any(target_os = "linux", windows)))]
pub fn print_pdf(path: &Path, _landscape: bool, _title: &str) -> Result<PrintOutcome, String> {
    std::process::Command::new("open")
        .args(["-a", "Preview"])
        .arg(path)
        .status()
        .map(|_| PrintOutcome::Printed)
        .map_err(|e| e.to_string())
}

/// `document` makes the PDF for the paper chosen in the dialog (None: the desktop did not say which).
#[cfg(target_os = "linux")]
fn print_through_portal(
    (landscape, paper): (bool, Option<&'static Paper>),
    title: &str,
    document: impl FnOnce(Option<PageSetup>) -> Result<std::fs::File, String>,
) -> Result<PrintOutcome, String> {
    use std::collections::HashMap;
    use std::os::fd::AsFd;
    use std::sync::atomic::{AtomicU32, Ordering};
    use zbus::zvariant::{Fd, OwnedValue, Value};

    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
    let sender = conn.unique_name().ok_or("no bus name")?.trim_start_matches(':').replace('.', "_");
    // Asks the portal and waits for its Response signal (listening starts before asking).
    let ask = |method: &str,
               body: &dyn Fn(&str) -> zbus::Result<zbus::Message>|
     -> Result<(u32, HashMap<String, OwnedValue>), String> {
        let token = format!("exoprint{}_{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed));
        let request = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            format!("/org/freedesktop/portal/desktop/request/{sender}/{token}"),
            "org.freedesktop.portal.Request",
        )
        .map_err(|e| e.to_string())?;
        let mut responses = request.receive_signal("Response").map_err(|e| e.to_string())?;
        body(&token).map_err(|e| format!("print portal ({method}): {e}"))?;
        let message = responses.next().ok_or("no answer from the print portal")?;
        message.body().deserialize().map_err(|e| e.to_string())
    };

    // The chosen orientation and paper are preselected in the dialog.
    let orientation = if landscape { "landscape" } else { "portrait" };
    let (code, results) = ask("PreparePrint", &|token| {
        let mut settings: HashMap<&str, Value> = HashMap::new();
        settings.insert("orientation", Value::from(orientation));
        let mut page_setup: HashMap<&str, Value> = HashMap::new();
        page_setup.insert("Orientation", Value::from(orientation));
        if let Some(paper) = paper {
            // "iso_a4": the name without the size.
            let name = paper.media.rsplit_once('_').map_or(paper.media, |(name, _)| name);
            settings.insert("paper-format", Value::from(name));
            settings.insert("paper-width", Value::from(paper.width_mm.to_string()));
            settings.insert("paper-height", Value::from(paper.height_mm.to_string()));
            page_setup.insert("Name", Value::from(name));
            page_setup.insert("PPDName", Value::from(paper.key));
            page_setup.insert("DisplayName", Value::from(paper.name));
            page_setup.insert("Width", Value::from(paper.width_mm));
            page_setup.insert("Height", Value::from(paper.height_mm));
        }
        let mut options: HashMap<&str, Value> = HashMap::new();
        options.insert("handle_token", Value::from(token));
        options.insert("modal", Value::from(true));
        conn.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Print"),
            "PreparePrint",
            &("", title, settings, page_setup, options),
        )
    })?;
    if let Some(end) = ended_early(code) {
        return end;
    }
    let print_token = results.get("token").and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
    let setup: HashMap<String, OwnedValue> = results
        .get("page-setup")
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    let number = |key: &str| setup.get(key).and_then(|v| f64::try_from(v).ok());
    let text = |key: &str| setup.get(key).and_then(|v| String::try_from(v.try_clone().ok()?).ok());
    let page = match (number("Width"), number("Height")) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(page_from_portal(
            w,
            h,
            (
                number("MarginTop").unwrap_or(0.0),
                number("MarginBottom").unwrap_or(0.0),
                number("MarginLeft").unwrap_or(0.0),
                number("MarginRight").unwrap_or(0.0),
            ),
            &text("Orientation").unwrap_or_else(|| orientation.to_string()),
        )),
        _ => None,
    };
    let file = document(page)?;

    let (code, _) = ask("Print", &|token| {
        let mut options: HashMap<&str, Value> = HashMap::new();
        options.insert("handle_token", Value::from(token));
        options.insert("token", Value::from(print_token));
        options.insert("modal", Value::from(true));
        conn.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Print"),
            "Print",
            &("", title, Fd::from(file.as_fd()), options),
        )
    })?;
    ended_early(code).unwrap_or(Ok(PrintOutcome::Printed))
}

/// The portal's answer: 0 = done, 1 = cancelled by the user, everything else = something went wrong.
#[cfg(target_os = "linux")]
fn ended_early(code: u32) -> Option<Result<PrintOutcome, String>> {
    match code {
        0 => None,
        1 => Some(Ok(PrintOutcome::Cancelled)),
        other => Some(Err(format!("the print system ended the job (code {other})"))),
    }
}

#[cfg(windows)]
fn gdi_print(
    img: &RgbaImage,
    layout: Layout,
    title: &str,
    default_printer: bool,
) -> Result<PrintOutcome, String> {
    let picture = |_| Some(std::borrow::Cow::Borrowed(img));
    gdi_print_pages((1, 0), layout, title, default_printer, picture)
}

/// Prints the pages of a document as pictures (`picture` makes them, one after the other); in the dialog the user
/// chooses which. A page larger than the paper is made smaller, a smaller one keeps its size.
#[cfg(windows)]
pub fn print_pages(
    pages: &[(f64, f64)],
    current: usize,
    title: &str,
    picture: impl Fn(usize) -> Option<RgbaImage>,
) -> Result<PrintOutcome, String> {
    let picture = |page| picture(page).map(std::borrow::Cow::Owned);
    let landscape = pages.get(current).is_some_and(|(w, h)| w > h);
    let layout = Layout { dpi: 300.0, fit: PrintFit::OriginalSize, landscape, paper: None };
    gdi_print_pages((pages.len(), current), layout, title, false, picture)
}

/// Windows: the print dialog (or the default printer without it), then the pictures drawn with GDI, one on each page.
/// `count`: how many there are, and the one chosen in the dialog at first.
#[cfg(windows)]
fn gdi_print_pages<'a>(
    (count, current): (usize, usize),
    Layout { dpi, fit, landscape, paper }: Layout,
    title: &str,
    default_printer: bool,
    picture: impl Fn(usize) -> Option<std::borrow::Cow<'a, RgbaImage>>,
) -> Result<PrintOutcome, String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteDC, GetDeviceCaps, ResetDCW, SetStretchBltMode, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DEVMODEW, DIB_RGB_COLORS, DMORIENT_LANDSCAPE, DMORIENT_PORTRAIT, DM_FORMNAME, DM_ORIENTATION,
        DM_PAPERLENGTH, DM_PAPERSIZE, DM_PAPERWIDTH, HALFTONE, HORZRES, LOGPIXELSX, LOGPIXELSY,
        PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY, VERTRES,
    };
    use windows_sys::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        PrintDlgW, PD_NOPAGENUMS, PD_NOSELECTION, PD_PAGENUMS, PD_RETURNDC, PD_RETURNDEFAULT,
        PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW,
    };

    // SAFETY: plain Win32 calls with structures filled here; every handle is freed before returning.
    unsafe {
        let mut dialog: PRINTDLGW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        dialog.Flags = PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        let page_number = |page: usize| u16::try_from(page).unwrap_or(u16::MAX);
        if count > 1 {
            // "Pages from … to …" is offered; all of them unless the user chooses it.
            (dialog.nMinPage, dialog.nMaxPage) = (1, page_number(count));
            (dialog.nFromPage, dialog.nToPage) = (page_number(current + 1), page_number(current + 1));
        } else {
            dialog.Flags |= PD_NOPAGENUMS;
        }
        if default_printer {
            dialog.Flags |= PD_RETURNDEFAULT;
        }
        dialog.nCopies = 1;
        // Paper, portrait or landscape is written into the settings of the default printer (for this job only).
        let turn = |settings| {
            let mode = GlobalLock(settings).cast::<DEVMODEW>();
            if !mode.is_null() {
                (*mode).dmFields |= DM_ORIENTATION;
                (*mode).Anonymous1.Anonymous1.dmOrientation =
                    (if landscape { DMORIENT_LANDSCAPE } else { DMORIENT_PORTRAIT }) as i16;
                if let Some(paper) = paper {
                    // The name of the old paper would win.
                    (*mode).dmFields = ((*mode).dmFields | DM_PAPERSIZE) & !DM_FORMNAME;
                    let size = &mut (*mode).Anonymous1.Anonymous1;
                    if paper.windows != 0 {
                        size.dmPaperSize = paper.windows;
                        (*mode).dmFields &= !(DM_PAPERWIDTH | DM_PAPERLENGTH);
                    } else {
                        // DMPAPER_USER, in tenths of a millimetre.
                        size.dmPaperSize = 256;
                        size.dmPaperWidth = (paper.width_mm * 10.0) as i16;
                        size.dmPaperLength = (paper.height_mm * 10.0) as i16;
                        (*mode).dmFields |= DM_PAPERWIDTH | DM_PAPERLENGTH;
                    }
                }
            }
            mode
        };
        if !default_printer {
            let mut usual: PRINTDLGW = std::mem::zeroed();
            usual.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
            usual.Flags = PD_RETURNDEFAULT;
            // (Without a default printer the dialog opens as it is.)
            if PrintDlgW(&mut usual) != 0 {
                turn(usual.hDevMode);
                GlobalUnlock(usual.hDevMode);
                (dialog.hDevMode, dialog.hDevNames) = (usual.hDevMode, usual.hDevNames);
            }
        }
        let shown = PrintDlgW(&mut dialog);
        if default_printer && shown != 0 && !dialog.hDC.is_null() {
            let mode = turn(dialog.hDevMode);
            if !mode.is_null() {
                ResetDCW(dialog.hDC, mode);
                GlobalUnlock(dialog.hDevMode);
            }
        }
        for handle in [dialog.hDevMode, dialog.hDevNames] {
            if !handle.is_null() {
                GlobalFree(handle);
            }
        }
        if shown == 0 || dialog.hDC.is_null() {
            return if default_printer {
                Err("no default printer".into())
            } else {
                Ok(PrintOutcome::Cancelled)
            };
        }
        let dc = dialog.hDC;
        let caps = |index| GetDeviceCaps(dc, index as i32) as f64;
        let (dpi_x, dpi_y) = (caps(LOGPIXELSX).max(1.0), caps(LOGPIXELSY).max(1.0));
        let (paper_w, paper_h) = (caps(PHYSICALWIDTH), caps(PHYSICALHEIGHT));
        let (off_x, off_y) = (caps(PHYSICALOFFSETX), caps(PHYSICALOFFSETY));
        let (print_w, print_h) = (caps(HORZRES), caps(VERTRES));
        let mm_x = |px: f64| px / dpi_x * 25.4;
        let mm_y = |px: f64| px / dpi_y * 25.4;
        // The printer's unprintable edges are the margins.
        let page = PageSetup {
            width_mm: mm_x(paper_w),
            height_mm: mm_y(paper_h),
            margin_left_mm: mm_x(off_x),
            margin_top_mm: mm_y(off_y),
            margin_right_mm: mm_x((paper_w - print_w - off_x).max(0.0)),
            margin_bottom_mm: mm_y((paper_h - print_h - off_y).max(0.0)),
        };
        let chosen = if dialog.Flags & PD_PAGENUMS != 0 {
            usize::from(dialog.nFromPage.max(1)) - 1..usize::from(dialog.nToPage).min(count)
        } else {
            0..count
        };
        let name: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let doc = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: name.as_ptr(),
            lpszOutput: std::ptr::null(),
            lpszDatatype: std::ptr::null(),
            fwType: 0,
        };
        // One after the other: all of them together would not fit into the memory.
        let print_one = |number: usize| -> Option<()> {
            let img = picture(number)?;
            let place = image_rect_on_page(img.width(), img.height(), dpi, &page, fit);
            let (w, h, rgb) = rgb_on_white(&img, place.crop);
            // GDI wants blue, green, red, unused, top row first (negative height).
            let mut bgrx = Vec::with_capacity(w as usize * h as usize * 4);
            for pixel in rgb.chunks_exact(3) {
                bgrx.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 0]);
            }
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            if StartPage(dc) <= 0 {
                return None;
            }
            SetStretchBltMode(dc, HALFTONE);
            // Device coordinates start at the printable corner, not at the paper's.
            let dest_x = (place.x_mm / 25.4 * dpi_x - off_x).round() as i32;
            let dest_y = (place.y_mm / 25.4 * dpi_y - off_y).round() as i32;
            let dest_w = (place.w_mm / 25.4 * dpi_x).round() as i32;
            let dest_h = (place.h_mm / 25.4 * dpi_y).round() as i32;
            let drawn = StretchDIBits(
                dc,
                dest_x,
                dest_y,
                dest_w,
                dest_h,
                0,
                0,
                w as i32,
                h as i32,
                bgrx.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            (EndPage(dc) > 0 && drawn != 0).then_some(())
        };
        let mut result = Err("the printer refused the job".to_string());
        if StartDocW(dc, &doc) > 0 {
            result = match chosen.clone().find(|number| print_one(*number).is_none()) {
                None => Ok(PrintOutcome::Printed),
                Some(number) if count > 1 => Err(format!("page {} could not be printed", number + 1)),
                Some(_) => result,
            };
            EndDoc(dc);
        }
        DeleteDC(dc);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn original_size_300dpi_a4() {
        let place = image_rect_on_page(2480, 3508, 300.0, &PageSetup::a4(0.0), PrintFit::OriginalSize);
        assert!(near(place.w_mm, 210.0) && near(place.h_mm, 297.0), "{place:?}");
        assert!(near(place.x_mm, 0.0) && near(place.y_mm, 0.0), "{place:?}");
    }

    #[test]
    fn original_size_too_large_is_made_smaller() {
        // 72 DPI photo of 6000 px: 2117 mm wide, shrunk into the 190 mm of A4 with 10 mm margins.
        let place = image_rect_on_page(6000, 4000, 72.0, &PageSetup::a4(10.0), PrintFit::OriginalSize);
        assert!(near(place.w_mm, 190.0), "{place:?}");
        assert!(near(place.h_mm, 190.0 * 4000.0 / 6000.0), "{place:?}");
    }

    #[test]
    fn fit_page_keeps_aspect() {
        let place = image_rect_on_page(4000, 1000, 300.0, &PageSetup::a4(10.0), PrintFit::FitPage);
        assert!(near(place.w_mm, 190.0) && near(place.h_mm, 47.5), "{place:?}");
        assert!(near(place.x_mm, 10.0), "{place:?}");
        assert!(near(place.y_mm, 10.0 + (277.0 - 47.5) / 2.0), "centred: {place:?}");
        assert_eq!(place.crop, (0, 0, 4000, 1000));
    }

    #[test]
    fn fill_page_covers_page() {
        let page = PageSetup::a4(0.0);
        let place = image_rect_on_page(4000, 1000, 300.0, &page, PrintFit::FillPage);
        assert!(near(place.x_mm, 0.0) && near(place.y_mm, 0.0), "{place:?}");
        assert!(near(place.w_mm, 210.0) && near(place.h_mm, 297.0), "{place:?}");
        // The middle part of the image with the paper's aspect ratio: 1000 high, 707 wide.
        let (x, y, w, h) = place.crop;
        assert_eq!((y, h), (0, 1000));
        assert_eq!(w, 707);
        assert_eq!(x, (4000 - 707) / 2);
    }

    #[test]
    fn pdf_is_valid() {
        let mut img = RgbaImage::from_pixel(30, 20, image::Rgba([200, 10, 10, 255]));
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        let pdf = make_pdf(&img, 96.0, &PageSetup::a4(10.0), PrintFit::FitPage).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Width 30 /Height 20"));
        // The xref table points at the objects.
        let start: usize =
            text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(pdf[start..].starts_with(b"xref"));
        // The xref part is plain ASCII (the lossy text above has other byte offsets: the picture is binary).
        let xref = std::str::from_utf8(&pdf[start..]).unwrap();
        let first: usize = xref.lines().nth(3).unwrap()[..10].parse().unwrap();
        assert!(pdf[first..].starts_with(b"1 0 obj"));
    }

    #[test]
    fn transparent_prints_white() {
        let img = RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 0]));
        assert_eq!(rgb_on_white(&img, (0, 0, 1, 1)).2, vec![255, 255, 255]);
    }

    #[test]
    fn dpi_from_jfif_and_png() {
        let mut jfif = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
        jfif.extend_from_slice(b"JFIF\0");
        jfif.extend_from_slice(&[1, 1, 1, 0x01, 0x2C, 0x01, 0x2C, 0, 0]);
        assert_eq!(jfif_dpi(&jfif), Some(300.0));
        jfif[13] = 0; // aspect ratio only
        assert_eq!(jfif_dpi(&jfif), None);

        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&[0, 0, 0, 9]);
        png.extend_from_slice(b"pHYs");
        png.extend_from_slice(&11811u32.to_be_bytes());
        png.extend_from_slice(&11811u32.to_be_bytes());
        png.push(1);
        assert_eq!(png_dpi(&png), Some(300.0));
    }

    #[test]
    fn paper_by_region() {
        assert_eq!(default_paper("en-US", 0.0), PageSetup::letter(0.0));
        assert_eq!(default_paper("hu-HU", 0.0), PageSetup::a4(0.0));
        assert_eq!(default_paper("de_DE.UTF-8", 0.0), PageSetup::a4(0.0));
        assert_eq!(default_paper("", 0.0), PageSetup::a4(0.0));
    }

    #[test]
    fn landscape_and_portrait_paper() {
        let layout = |landscape, paper| Layout { dpi: 96.0, fit: PrintFit::FitPage, landscape, paper };
        let (standing, lying) = (layout(false, None).page(), layout(true, None).page());
        assert!(standing.height_mm > standing.width_mm);
        assert_eq!((lying.width_mm, lying.height_mm), (standing.height_mm, standing.width_mm));
        assert_eq!(paper_name(&lying), paper_name(&standing));
        // A portrait picture on lying paper: as high as the paper allows.
        let place = image_rect_on_page(1000, 2000, 96.0, &lying, PrintFit::FitPage);
        assert!(near(place.h_mm, lying.height_mm - 10.0) && place.w_mm < place.h_mm, "{place:?}");
    }

    #[test]
    fn paper_sizes() {
        for paper in &PAPERS {
            let page = PageSetup::new(paper.width_mm, paper.height_mm, 5.0);
            assert_eq!(paper_name(&page), paper.name);
            assert_eq!(paper_name(&page.turned()), paper.name);
        }
        assert_eq!(paper_name(&PageSetup::new(62.0, 100.0, 0.0)), "62 × 100 mm");
        // What the systems say.
        let printer = "Duplex/2-Sided: *None Tumble\nPageSize/Media Size: Letter *A5.Borderless A4\n";
        assert_eq!(paper_of_printer(printer), Some((148.0, 210.0)));
        assert_eq!(paper_of_printer("PageSize/Media Size: Letter A4\n"), None);
        assert_eq!(paper_by_name("iso_a4_210x297mm"), Some((210.0, 297.0)));
        assert_eq!(paper_by_name("letter\n"), Some((215.9, 279.4)));
        assert_eq!(paper_of_locale("height=279\nwidth=216\n"), Some((215.9, 279.4)));
        assert_eq!(paper_of_locale("nothing"), None);
    }

    #[test]
    fn portal_landscape_turns_paper_and_margins() {
        let page = page_from_portal(210.0, 297.0, (1.0, 2.0, 3.0, 4.0), "landscape");
        assert_eq!((page.width_mm, page.height_mm), (297.0, 210.0));
        // The paper's left edge is the top now.
        assert_eq!(page.margin_top_mm, 3.0);
        assert_eq!(page.margin_bottom_mm, 4.0);
        assert_eq!(page.margin_left_mm, 2.0);
        assert_eq!(page.margin_right_mm, 1.0);
        let portrait = page_from_portal(210.0, 297.0, (1.0, 2.0, 3.0, 4.0), "portrait");
        assert_eq!((portrait.width_mm, portrait.margin_top_mm), (210.0, 1.0));
        // A label that is wider than high, and a paper the desktop turned already.
        for orientation in ["portrait", "landscape"] {
            let page = page_from_portal(90.0, 40.0, (0.0, 0.0, 0.0, 0.0), orientation);
            assert_eq!((page.width_mm, page.height_mm), (90.0, 40.0));
        }
    }
}
