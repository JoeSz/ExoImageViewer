// The window for choosing an area on Windows: without a frame, over all monitors, always on top. It shows the still
// picture (area.rs). It runs its own message loop on the calling (worker) thread and closes itself at the end.

use std::cell::RefCell;

use image::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, GdiFlush, InvalidateRect, SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, DT_CALCRECT, DT_NOPREFIX, DT_SINGLELINE, HBITMAP, HDC, HFONT, PAINTSTRUCT,
    SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, LoadCursorW, PostMessageW,
    RegisterClassW, SetCursor, SetForegroundWindow, ShowWindow, UnregisterClassW, CS_DBLCLKS, IDC_CROSS,
    IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, MSG, SW_SHOW, WM_APP, WM_CLOSE,
    WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::area::{label_place, Area, Choice, Picker, Still};
use crate::view::Handle;

struct Overlay {
    still: Still,
    picker: Picker,
    monitors: Vec<Area>,
    /// The picture that goes to the screen: GDI's bitmap and its pixels.
    buffer: HDC,
    pixels: *mut u32,
    font: HFONT,
    line: i32,
    padding: i32,
    /// Before there is a selection, and next to the size of one.
    start_text: String,
    end_text: String,
    /// Decided with a key or button that is still down. It ends when that is let go: otherwise the window below
    /// would get the rest (a held Escape would close the viewer).
    decided: Option<Choice>,
    choice: Option<Choice>,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn rect(a: Area) -> RECT {
    RECT { left: a.l, top: a.t, right: a.r, bottom: a.b }
}

impl Overlay {
    fn text_size(&self, text: &str) -> (i32, i32) {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let flags = DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX;
        // SAFETY: the text ends with 0 and is only read; the device context lives as long as self.
        unsafe { DrawTextW(self.buffer, wide(text).as_ptr(), -1, &mut r, flags) };
        (r.right + 2 * self.padding, r.bottom + 2 * self.padding)
    }

    /// The texts to show and where.
    fn labels(&self) -> Vec<(Area, String)> {
        let place = |x: i32, y: i32, size: (i32, i32)| Area { l: x, t: y, r: x + size.0, b: y + size.1 };
        match self.picker.selection {
            Some(s) => {
                let text = format!("{} × {}   {}", s.w, s.h, self.end_text);
                let size = self.text_size(&text);
                let (x, y) = label_place(s, size, self.line * 5, &self.monitors);
                vec![(place(x, y, size), text)]
            }
            None if self.picker.dragging() => Vec::new(),
            None => {
                let size = self.text_size(&self.start_text);
                let top = |m: &Area| place((m.l + m.r - size.0) / 2, m.t + (m.b - m.t) / 12, size);
                self.monitors.iter().map(|m| (top(m), self.start_text.clone())).collect()
            }
        }
    }

    /// Everything that is not just the dark picture.
    fn painted(&self) -> Option<Area> {
        let selection = self.picker.selection.map(|s| Still::painted(s, self.line));
        self.labels().into_iter().map(|(place, _)| place).chain(selection).reduce(Area::with)
    }

    /// Changes something and lets the changed part of the window be drawn again.
    fn change(&mut self, window: HWND, change: impl FnOnce(&mut Picker)) {
        let before = self.painted();
        change(&mut self.picker);
        if let Some(part) = before.into_iter().chain(self.painted()).reduce(Area::with) {
            // SAFETY: plain call for our own window; it only marks the part.
            unsafe { InvalidateRect(window, &rect(part), 0) };
        }
    }

    fn draw(&mut self, part: Area) {
        // SAFETY: the bitmap has w * h pixels of 4 bytes and lives as long as self; GDI has finished with it
        // (GdiFlush) and does nothing on this thread meanwhile.
        let out = unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, self.still.w as usize * self.still.h as usize)
        };
        self.still.draw(out, part, self.picker.selection, self.line);
        let labels = self.labels();
        for (place, _) in &labels {
            let place = place.cut(self.still.whole());
            for y in place.t..place.b {
                let row = y as usize * self.still.w as usize;
                out[row + place.l as usize..row + place.r.max(place.l) as usize].fill(0x0020_2326);
            }
        }
        for (place, text) in &labels {
            let mut inner = rect(place.grown(-self.padding));
            // SAFETY: as in text_size.
            unsafe {
                DrawTextW(self.buffer, wide(text).as_ptr(), -1, &mut inner, DT_SINGLELINE | DT_NOPREFIX);
            }
        }
    }

    fn cursor(&self, x: i32, y: i32) {
        let shape = match self.picker.handle_at(x, y) {
            Some(Handle::N | Handle::S) => IDC_SIZENS,
            Some(Handle::E | Handle::W) => IDC_SIZEWE,
            Some(Handle::NE | Handle::SW) => IDC_SIZENESW,
            Some(Handle::NW | Handle::SE) => IDC_SIZENWSE,
            Some(Handle::Inside) => IDC_SIZEALL,
            None => IDC_CROSS,
        };
        // SAFETY: the system's own cursors, nothing to release.
        unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), shape)) };
    }
}

/// Runs `f` with the overlay. None while it is in use: some calls send the next message at once.
fn with_overlay<T>(f: impl FnOnce(&mut Overlay) -> T) -> Option<T> {
    OVERLAY.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // The place of the mouse (signed: it can leave the window while a button is down).
    let (x, y) = (i32::from(l as i16), i32::from((l >> 16) as i16));
    // Ends when the key or button is let go.
    let finish = |overlay: &mut Overlay| {
        if overlay.decided.is_some() {
            overlay.choice = overlay.decided;
        }
    };
    match message {
        WM_PAINT => {
            // SAFETY: the usual pair of calls for the window of this message.
            let (screen, paint) = unsafe {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                (BeginPaint(window, &mut paint), paint)
            };
            let r = paint.rcPaint;
            with_overlay(|o| {
                o.draw(Area { l: r.left, t: r.top, r: r.right, b: r.bottom });
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                // SAFETY: both device contexts are valid here.
                unsafe { BitBlt(screen, r.left, r.top, w, h, o.buffer, r.left, r.top, SRCCOPY) };
            });
            // SAFETY: see BeginPaint.
            unsafe { EndPaint(window, &paint) };
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => 1,
        WM_LBUTTONDOWN => {
            with_overlay(|o| o.change(window, |p| p.press(x, y)));
            // SAFETY: plain call for our own window.
            unsafe { SetCapture(window) };
            0
        }
        WM_MOUSEMOVE => {
            with_overlay(|o| {
                if o.picker.dragging() {
                    o.change(window, |p| p.move_to(x, y));
                } else {
                    o.cursor(x, y);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            with_overlay(|o| {
                o.change(window, |p| {
                    p.move_to(x, y);
                    p.release();
                });
                finish(o);
            });
            // SAFETY: plain call.
            unsafe { ReleaseCapture() };
            0
        }
        WM_LBUTTONDBLCLK => {
            with_overlay(|o| {
                if o.picker.handle_at(x, y).is_some() {
                    o.decided = o.picker.accept();
                } else {
                    // Two quick clicks, the second one drags.
                    o.change(window, |p| p.press(x, y));
                }
            });
            // SAFETY: plain call for our own window.
            unsafe { SetCapture(window) };
            0
        }
        WM_RBUTTONUP => {
            with_overlay(|o| {
                let mut choice = None;
                o.change(window, |p| choice = p.step_back());
                o.choice = choice;
            });
            0
        }
        WM_KEYDOWN => {
            // SAFETY: plain queries.
            let held = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
            let step = if held(VK_CONTROL) { 10 } else { 1 };
            let nudge = |dx: i32, dy: i32| {
                with_overlay(|o| o.change(window, |p| p.nudge(dx * step, dy * step, held(VK_SHIFT))));
            };
            match w as u16 {
                VK_LEFT => nudge(-1, 0),
                VK_RIGHT => nudge(1, 0),
                VK_UP => nudge(0, -1),
                VK_DOWN => nudge(0, 1),
                VK_RETURN => {
                    with_overlay(|o| o.decided = o.picker.accept());
                }
                VK_ESCAPE => {
                    with_overlay(|o| o.decided = Some(Choice::Cancel));
                }
                _ => {}
            }
            0
        }
        WM_KEYUP => {
            if matches!(w as u16, VK_RETURN | VK_ESCAPE) {
                with_overlay(finish);
            }
            0
        }
        // Alt+F4, or the monitors are not the same any more.
        WM_CLOSE | WM_DISPLAYCHANGE => {
            with_overlay(|o| o.choice = Some(Choice::Cancel));
            // SAFETY: wakes the loop, which may be waiting (this message can come without passing it).
            unsafe { PostMessageW(window, WM_APP, 0, 0) };
            0
        }
        // SAFETY: everything else as Windows does it.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// The bitmap that is drawn into, with its device context.
fn create_buffer(w: i32, h: i32) -> Option<(HDC, HBITMAP, *mut u32)> {
    // SAFETY: GDI calls with structures on the stack; what was created is released if the rest fails.
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h; // top-down rows
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dc.is_null() || bitmap.is_null() || bits.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        Some((dc, bitmap, bits.cast()))
    }
}

/// Lets the user choose an area of `image` (all monitors; its top left corner is at `origin` on the desktop).
/// `monitors`: their places in the image. None: the window could not be shown.
pub fn choose(
    image: &RgbaImage,
    origin: (i32, i32),
    monitors: Vec<Area>,
    scale: f64,
    (start_text, end_text): (String, String),
) -> Option<Choice> {
    let still = Still::new(image);
    let (w, h) = (still.w, still.h);
    let (buffer, bitmap, pixels) = create_buffer(w, h)?;
    let px = |v: f64| (v * scale).round().max(1.0) as i32;
    let class = wide("ExoImageViewerArea");
    // SAFETY: the window and everything made here lives and ends on this thread, inside this function.
    unsafe {
        let old_bitmap = SelectObject(buffer, bitmap);
        let font = CreateFontW(-px(15.0), 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
        let old_font = SelectObject(buffer, font);
        SetBkMode(buffer, TRANSPARENT as i32);
        SetTextColor(buffer, 0x00FF_FFFF);
        OVERLAY.with(|cell| {
            *cell.borrow_mut() = Some(Overlay {
                still,
                picker: Picker::new(w as u32, h as u32, f64::from(px(7.0))),
                monitors,
                buffer,
                pixels,
                font,
                line: px(1.5),
                padding: px(8.0),
                start_text,
                end_text,
                decided: None,
                choice: None,
            });
        });

        let instance = GetModuleHandleW(std::ptr::null());
        let mut kind: WNDCLASSW = std::mem::zeroed();
        kind.style = CS_DBLCLKS;
        kind.lpfnWndProc = Some(on_message);
        kind.hInstance = instance;
        kind.lpszClassName = class.as_ptr();
        RegisterClassW(&kind);
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("ExoImageViewer").as_ptr(),
            WS_POPUP,
            origin.0,
            origin.1,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if !window.is_null() {
            ShowWindow(window, SW_SHOW);
            // If Windows refuses this, the first click does it.
            SetForegroundWindow(window);
            SetFocus(window);
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_CROSS));
            let mut message: MSG = std::mem::zeroed();
            while with_overlay(|o| o.choice.is_none()) == Some(true)
                && GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0
            {
                DispatchMessageW(&message);
            }
            DestroyWindow(window);
        }
        UnregisterClassW(class.as_ptr(), instance);

        let overlay = OVERLAY.with(|cell| cell.borrow_mut().take());
        SelectObject(buffer, old_font);
        SelectObject(buffer, old_bitmap);
        if let Some(overlay) = &overlay {
            DeleteObject(overlay.font);
        }
        DeleteObject(bitmap);
        DeleteDC(buffer);
        if window.is_null() {
            return None;
        }
        Some(overlay.and_then(|o| o.choice).unwrap_or(Choice::Cancel))
    }
}
