//! The small orb's own window on Windows. It hands Windows a finished picture
//! in which every pixel says how solid it is (a "layered window"), so only the
//! round orb is seen, whatever the graphics driver can do. Clicks beside the
//! round part go to what lies behind it.
//!
//! This is the only file that talks to Windows directly. The window lives on
//! its own thread; other threads only leave a wish and knock.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use eframe::egui::{self, Pos2, pos2};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_LBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    HWND_TOPMOST, IDC_HAND, KillTimer, LoadCursorW, MSG, PostMessageW, RegisterClassExW, SM_SWAPBUTTON, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetTimer, SetWindowPos, SetWindowTextW,
    ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::companion::{Companion, Did, ORB_SIZE, Press, spoken};
use crate::energy::CoreState;
use crate::picture::Canvas;

/// "Look at your wish and at the state again."
const KNOCK: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Windows rounds timers up to steps of about 16 ms, so this gives about 20 pictures a second.
const PICTURE_EVERY_MS: u32 = 45;
const PICTURE_TIMER: usize = 1;
const HELD_TIMER: usize = 2;
const HELD_EVERY_MS: u32 = 10;

/// What the main window wants. Places are in points, as everywhere else.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wish {
    at: Pos2,
    scale: f32,
    shown: bool,
}

pub struct DesktopOrb {
    /// The window's handle, as a number so that every thread may hold it.
    window: isize,
    wish: Arc<Mutex<Wish>>,
}

impl DesktopOrb {
    pub fn start(owner: Arc<Companion>, ctx: egui::Context) -> Result<Self, String> {
        let wish = Arc::new(Mutex::new(Wish {
            at: Pos2::ZERO,
            scale: 1.0,
            shown: false,
        }));
        let (tell, told) = mpsc::channel();
        let wishes = Arc::clone(&wish);
        std::thread::Builder::new()
            .name("small-orb".into())
            .spawn(move || match create_window() {
                Ok(window) => {
                    let _ = tell.send(Ok(window as isize));
                    Orb::new(window, owner, ctx, wishes).run();
                }
                Err(err) => {
                    let _ = tell.send(Err(err));
                }
            })
            .map_err(|err| err.to_string())?;
        let window = told.recv().map_err(|err| err.to_string())??;
        Ok(Self { window, wish })
    }

    pub fn show(&self, at: Pos2, scale: f32) {
        self.want(Wish { at, scale, shown: true });
    }

    pub fn hide(&self) {
        let now = *self.wish.lock().unwrap_or_else(PoisonError::into_inner);
        self.want(Wish { shown: false, ..now });
    }

    fn want(&self, new: Wish) {
        let mut wish = self.wish.lock().unwrap_or_else(PoisonError::into_inner);
        if *wish != new {
            *wish = new;
            self.wake();
        }
    }

    pub fn wake(&self) {
        // SAFETY: posting takes no pointers and is allowed from any thread;
        // the window is never destroyed before the program ends.
        unsafe { PostMessageW(self.window as HWND, KNOCK, 0, 0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn failed(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

fn create_window() -> Result<HWND, String> {
    let (class, title) = (wide("JarvisSmallOrb"), wide("JARVIS orb"));
    // SAFETY: `class` and `title` are zero-terminated and live until the end of
    // this function; Windows copies both. All other pointers may be null here.
    unsafe {
        let program = GetModuleHandleW(null());
        let description = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            // The mouse is handled in `Orb::run`, so nothing special is needed here.
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: program,
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&description) == 0 {
            return Err(failed("RegisterClassExW"));
        }
        // Never takes the keyboard, is not in the taskbar and stays on top.
        let kind = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let (class, title) = (class.as_ptr(), title.as_ptr());
        let (parent, menu) = (null_mut(), null_mut());
        let window = CreateWindowExW(kind, class, title, WS_POPUP, 0, 0, 1, 1, parent, menu, program, null());
        if window.is_null() {
            return Err(failed("CreateWindowExW"));
        }
        Ok(window)
    }
}

/// The memory from which Windows takes the picture.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
    canvas: Canvas,
}

impl Surface {
    fn new(size: usize) -> Option<Self> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32), // from the top down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        let info = BITMAPINFO {
            bmiHeader: header,
            ..Default::default()
        };
        let mut bits = null_mut();
        // SAFETY: `info` and `bits` live through the calls. What was made
        // before a failure is given back.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                before: SelectObject(dc, bitmap),
                bits: bits.cast(),
                canvas: Canvas::new(size),
            })
        }
    }

    fn show(&mut self, window: HWND) {
        let size = self.canvas.size();
        let bytes = self.canvas.finish();
        let area = SIZE {
            cx: size as i32,
            cy: size as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: the bitmap was made for size x size pixels of four bytes,
        // which is exactly the length of `bytes`; the structures outlive the call.
        // A refusal (for example a locked screen) is mended by the next picture.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.bits, bytes.len());
            let from = POINT { x: 0, y: 0 };
            UpdateLayeredWindow(window, null_mut(), null(), &area, self.dc, &from, 0, &blend, ULW_ALPHA);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: all three came from `new` and are used nowhere else.
        unsafe {
            SelectObject(self.dc, self.before);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

struct Orb {
    window: HWND,
    owner: Arc<Companion>,
    ctx: egui::Context,
    wishes: Arc<Mutex<Wish>>,
    /// The wish that was fulfilled last.
    done: Option<Wish>,
    /// Where the orb is, in points.
    at: Pos2,
    press: Press,
    pressed_at: Pos2,
    hovered: bool,
    ticking: bool,
    named: Option<CoreState>,
    surface: Option<Surface>,
}

impl Orb {
    fn new(window: HWND, owner: Arc<Companion>, ctx: egui::Context, wishes: Arc<Mutex<Wish>>) -> Self {
        Self {
            window,
            owner,
            ctx,
            wishes,
            done: None,
            at: Pos2::ZERO,
            press: Press::default(),
            pressed_at: Pos2::ZERO,
            hovered: false,
            ticking: false,
            named: None,
            surface: None,
        }
    }

    fn scale(&self) -> f32 {
        self.done.map_or(1.0, |w| w.scale)
    }

    fn run(mut self) {
        let mut msg = MSG::default();
        // SAFETY: `msg` is valid for writing and belongs to this thread.
        while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
            match msg.message {
                KNOCK => {
                    self.fulfil();
                    self.draw();
                }
                WM_TIMER if msg.wParam == HELD_TIMER => self.while_held(),
                WM_TIMER => self.draw(),
                WM_LBUTTONDOWN => self.pressed(self.in_points(msg.pt)),
                WM_LBUTTONDBLCLK => {
                    let did = self.press.double();
                    self.owner.report(&self.ctx, did);
                }
                WM_MOUSEMOVE => self.mouse_over(),
                WM_LBUTTONUP => self.released(),
                WM_MOUSELEAVE => {
                    self.hovered = false;
                    self.draw();
                }
                // SAFETY: `msg` came from GetMessageW just now.
                _ => unsafe {
                    DispatchMessageW(&msg);
                },
            }
        }
    }

    fn fulfil(&mut self) {
        let wish = *self.wishes.lock().unwrap_or_else(PoisonError::into_inner);
        if self.done == Some(wish) || self.press.is_drag() {
            return;
        }
        let size = (ORB_SIZE * wish.scale).round().clamp(16.0, 1024.0) as usize;
        if self.surface.as_ref().is_none_or(|s| s.canvas.size() != size) {
            self.surface = Surface::new(size);
        }
        let before = self.done.replace(wish);
        let was_shown = before.is_some_and(|w| w.shown);
        match before {
            // Only larger or smaller (Ctrl and + or -): it stays where it is on the screen.
            Some(b) if b.at == wish.at => self.put((self.at.to_vec2() * b.scale / wish.scale).to_pos2()),
            _ => self.put(wish.at),
        }
        if wish.shown && !was_shown {
            self.draw(); // so that it never appears empty
        }
        let how = if wish.shown { SW_SHOWNOACTIVATE } else { SW_HIDE };
        // SAFETY: the window belongs to this thread. The second call puts it back
        // on top, for example after a program that covered the whole screen.
        unsafe {
            ShowWindow(self.window, how);
            let stay = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, stay);
        }
    }

    fn put(&mut self, at: Pos2) {
        self.at = at;
        self.owner.is_at(at);
        let on_screen = at * self.scale();
        let (x, y) = (on_screen.x.round() as i32, on_screen.y.round() as i32);
        // SAFETY: the window belongs to this thread.
        unsafe {
            SetWindowPos(
                self.window,
                null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    fn in_points(&self, at: POINT) -> Pos2 {
        pos2(at.x as f32, at.y as f32) / self.scale()
    }

    fn pressed(&mut self, mouse: Pos2) {
        self.press.down(mouse);
        self.pressed_at = self.at;
        // SAFETY: the window belongs to this thread; no function is handed over.
        unsafe {
            SetCapture(self.window);
            SetTimer(self.window, HELD_TIMER, HELD_EVERY_MS, None);
        }
    }

    /// Windows does not promise the mouse to a window in the background once
    /// the mouse has left it, so the orb looks for itself while it is held.
    fn while_held(&mut self) {
        let mut mouse = POINT::default();
        // SAFETY: `mouse` is valid for writing; the other two take plain numbers.
        let (known, held) = unsafe {
            let left = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
                VK_LBUTTON
            } else {
                VK_RBUTTON
            };
            (GetCursorPos(&mut mouse) != 0, GetAsyncKeyState(left.into()) < 0)
        };
        if !held {
            self.released();
        } else if let (true, Some(far)) = (known, self.press.moved(self.in_points(mouse))) {
            self.put(self.pressed_at + far);
        }
    }

    fn mouse_over(&mut self) {
        if !self.hovered {
            self.hovered = true;
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.window,
                dwHoverTime: 0,
            };
            // SAFETY: `leave` is filled in and lives through the call.
            unsafe { TrackMouseEvent(&mut leave) };
            self.draw();
        }
    }

    fn released(&mut self) {
        // SAFETY: gives back what `pressed` took; both may be called too often.
        unsafe {
            ReleaseCapture();
            KillTimer(self.window, HELD_TIMER);
        }
        self.dropped();
        if let Some(did) = self.press.up() {
            self.owner.report(&self.ctx, did);
        }
        self.fulfil(); // what was asked for during a drag
    }

    fn dropped(&mut self) {
        if !self.press.is_drag() {
            return;
        }
        // The orb is where it is wanted, until the main window says otherwise.
        self.wishes.lock().unwrap_or_else(PoisonError::into_inner).at = self.at;
        if let Some(done) = &mut self.done {
            done.at = self.at;
        }
        self.owner.report(&self.ctx, Did::Moved(self.at));
    }

    fn draw(&mut self) {
        let shown = self.done.is_some_and(|w| w.shown);
        let mut moving = false;
        if let (true, Some(surface)) = (shown, &mut self.surface) {
            let state;
            (state, moving) = self.owner.draw(&mut surface.canvas, self.hovered);
            surface.show(self.window);
            if self.named != Some(state) {
                self.named = Some(state);
                let words = wide(&spoken(state));
                // SAFETY: `words` is zero-terminated and lives through the call.
                unsafe { SetWindowTextW(self.window, words.as_ptr()) };
            }
        }
        if moving != self.ticking {
            self.ticking = moving;
            // SAFETY: the window belongs to this thread; no function is handed over.
            unsafe {
                if moving {
                    SetTimer(self.window, PICTURE_TIMER, PICTURE_EVERY_MS, None);
                } else {
                    KillTimer(self.window, PICTURE_TIMER);
                }
            }
        }
    }
}
