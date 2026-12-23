// Screenshots on Windows through GDI: the program is per-monitor DPI aware, so screen coordinates are native
// pixels and every monitor comes at its full resolution, also with mixed scaling. The parts of the virtual desktop
// that no monitor covers stay transparent.

use image::RgbaImage;

use super::area::{Area, Choice};
use super::{Shot, ShotNote};
use windows_sys::Win32::Foundation::{BOOL, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetClientRect, GetCursorInfo, GetCursorPos, GetForegroundWindow, GetIconInfo,
    GetSystemMetrics, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, ICONINFO, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// Native pixels without the window system's scaling (also when no window was created, --no-gui).
fn dpi_aware() {
    // SAFETY: plain call; fails harmlessly when the awareness is already set.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// The rectangles of all monitors (native pixels, virtual desktop coordinates).
fn monitors() -> Vec<RECT> {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec passed below, alive during EnumDisplayMonitors.
        let list = unsafe { &mut *(data as *mut Vec<RECT>) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            list.push(info.rcMonitor);
        }
        1
    }
    let mut list: Vec<RECT> = Vec::new();
    // SAFETY: the callback only touches `list` through the pointer given here.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect),
            &mut list as *mut _ as LPARAM,
        );
    }
    list
}

/// Copies a rectangle of the screen (native pixels) into an RGBA picture.
fn grab(r: RECT) -> Result<RgbaImage, String> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return Err("empty area".into());
    }
    let mut data = vec![0u8; w as usize * h as usize * 4];
    // SAFETY: GDI objects created here are released before returning; the buffer has room for w*h*4 bytes.
    let lines = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bitmap);
        let copied = BitBlt(mem, 0, 0, w, h, screen, r.left, r.top, SRCCOPY | CAPTUREBLT);
        if super::with_pointer() {
            draw_pointer(mem, r);
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h; // top-down rows
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let lines = if copied != 0 {
            GetDIBits(mem, bitmap, 0, h as u32, data.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS)
        } else {
            0
        };
        SelectObject(mem, old);
        DeleteObject(bitmap);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        lines
    };
    if lines == 0 {
        return Err("the screen could not be read".into());
    }
    // BGRX -> RGBA
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    RgbaImage::from_raw(w as u32, h as u32, data).ok_or_else(|| "bad picture size".into())
}

/// The mouse pointer onto the copy of `r` (the copy itself never contains it).
///
/// # Safety
/// `copy` is a device context with a bitmap in it.
unsafe fn draw_pointer(copy: HDC, r: RECT) {
    // SAFETY: the structures live on the stack; the two bitmaps of the pointer belong to us and are released.
    unsafe {
        let mut cursor: CURSORINFO = std::mem::zeroed();
        cursor.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut cursor) == 0 || cursor.flags & CURSOR_SHOWING == 0 {
            return;
        }
        let mut icon: ICONINFO = std::mem::zeroed();
        if GetIconInfo(cursor.hCursor, &mut icon) == 0 {
            return;
        }
        for bitmap in [icon.hbmMask, icon.hbmColor] {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
        }
        let x = cursor.ptScreenPos.x - icon.xHotspot as i32 - r.left;
        let y = cursor.ptScreenPos.y - icon.yHotspot as i32 - r.top;
        DrawIconEx(copy, x, y, cursor.hCursor, 0, 0, 0, std::ptr::null_mut(), DI_NORMAL);
    }
}

/// The rectangle around all monitors.
fn desktop() -> RECT {
    // SAFETY: plain metric queries.
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        RECT {
            left: x,
            top: y,
            right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

/// The user chooses an area on the still, darkened picture of all monitors.
pub fn area(texts: (String, String)) -> Result<Shot, String> {
    let image = all_monitors()?;
    let r = desktop();
    let place =
        |m: RECT| Area { l: m.left - r.left, t: m.top - r.top, r: m.right - r.left, b: m.bottom - r.top };
    let screens = monitors().into_iter().map(place).collect();
    let scale = crate::screen::query().map_or(1.0, |s| s.scale);
    match super::area_window::choose(&image, (r.left, r.top), screens, scale, texts) {
        Some(Choice::Take(s)) => {
            let image = image::imageops::crop_imm(&image, s.x, s.y, s.w, s.h).to_image();
            Ok(Shot { image, note: None })
        }
        Some(Choice::Cancel) => Err(super::CANCELLED.into()),
        None => Ok(Shot { image, note: Some(ShotNote::CropYourself) }),
    }
}

pub fn all_monitors() -> Result<RgbaImage, String> {
    dpi_aware();
    let r = desktop();
    let full = grab(r)?;
    let screens = monitors();
    if screens.len() <= 1 {
        return Ok(full);
    }
    // Only what a monitor shows; the rest of the bounding rectangle transparent.
    let mut out = RgbaImage::new(full.width(), full.height());
    for m in screens {
        let (x, y) = ((m.left - r.left).max(0) as u32, (m.top - r.top).max(0) as u32);
        let part =
            image::imageops::crop_imm(&full, x, y, (m.right - m.left) as u32, (m.bottom - m.top) as u32);
        image::imageops::replace(&mut out, &part.to_image(), i64::from(x), i64::from(y));
    }
    Ok(out)
}

pub fn current_monitor() -> Result<RgbaImage, String> {
    dpi_aware();
    // SAFETY: plain calls with out-structures on the stack.
    let r = unsafe {
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err("no monitor".into());
        }
        info.rcMonitor
    };
    grab(r)
}

/// `frame`: with its title bar and frame. (A program that draws its title bar itself has it inside.)
pub fn active_window(frame: bool) -> Result<RgbaImage, String> {
    dpi_aware();
    // SAFETY: the window handle is only used for reading its frame.
    let r = unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return Err("no active window".into());
        }
        if !frame {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let mut corner = POINT { x: 0, y: 0 };
            if GetClientRect(window, &mut r) == 0 || ClientToScreen(window, &mut corner) == 0 {
                return Err("the window could not be read".into());
            }
            let (left, top) = (corner.x, corner.y);
            return grab(RECT { left, top, right: left + r.right, bottom: top + r.bottom });
        }
        // The visible frame (without the invisible resize borders of Windows 10/11).
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let size = std::mem::size_of::<RECT>() as u32;
        if DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut r as *mut RECT).cast(),
            size,
        ) != 0
        {
            return Err("the window frame could not be read".into());
        }
        r
    };
    grab(r)
}
