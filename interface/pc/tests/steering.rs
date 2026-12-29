//! JARVIS's hands on a window that this test makes: what its parts are, pressing
//! and filling them, moving and closing it, the mouse, the keyboard, the
//! clipboard, a picture, and a program that is ended.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::ptr::null;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use jarvis_pc::elements::{self, Known};
use jarvis_pc::input::{self, Button, Key};
use jarvis_pc::{clip, desk, picture, programs};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BS_AUTOCHECKBOX, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, ES_AUTOVSCROLL,
    ES_MULTILINE, ES_PASSWORD, ES_READONLY, GetDlgItemTextW, GetMessageW, GetWindowRect, MSG, PostQuitMessage,
    RegisterClassW, SendDlgItemMessageW, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_DESTROY, WNDCLASSW, WS_BORDER,
    WS_CHILD, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
};

static PRESSED: AtomicU32 = AtomicU32::new(0);
/// The mouse and the window in front belong to one test at a time.
static ALONE: Mutex<()> = Mutex::new(());

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn hears(window: HWND, message: u32, what: WPARAM, more: LPARAM) -> LRESULT {
    // SAFETY: the usual answers of a window.
    unsafe {
        match message {
            WM_COMMAND if what == 1 => drop(PRESSED.fetch_add(1, Ordering::SeqCst)),
            WM_CLOSE => drop(DestroyWindow(window) != 0),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, what, more),
        }
    }
    0
}

/// A window with a button, a tick, and fields, in a thread of its own. It ends when it is closed.
fn window(title: &'static str) -> (std::thread::JoinHandle<()>, u64) {
    let thread = std::thread::spawn(move || {
        let (class, title) = (wide(title), wide(title));
        // SAFETY: the texts live until the window is gone, and the messages are heard in this thread.
        unsafe {
            let here = GetModuleHandleW(null());
            let kind = WNDCLASSW {
                lpfnWndProc: Some(hears),
                hInstance: here,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&raw const kind), 0);
            let make = |class: &str, text: &str, style: u32, (x, y, w, h), parent: HWND, id: usize| {
                let (class, text) = (wide(class), wide(text));
                let made = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    text.as_ptr(),
                    style,
                    x,
                    y,
                    w,
                    h,
                    parent,
                    id as _,
                    here,
                    null(),
                );
                assert!(!made.is_null());
                made
            };
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let main = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                60,
                60,
                460,
                360,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                here,
                null(),
            );
            let part = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
            let many = (ES_MULTILINE | ES_AUTOVSCROLL).cast_unsigned();
            make("BUTTON", "Press  me", part, (10, 10, 120, 30), main, 1);
            make(
                "BUTTON",
                "Tick me",
                part | BS_AUTOCHECKBOX.cast_unsigned(),
                (150, 10, 120, 30),
                main,
                2,
            );
            make("EDIT", "old", part | WS_BORDER, (10, 50, 300, 24), main, 3);
            make(
                "EDIT",
                "secret",
                part | WS_BORDER | ES_PASSWORD.cast_unsigned(),
                (10, 80, 300, 24),
                main,
                4,
            );
            make("EDIT", "many", part | WS_BORDER | many, (10, 110, 300, 80), main, 5);
            make(
                "EDIT",
                "fixed",
                part | WS_BORDER | ES_READONLY.cast_unsigned(),
                (10, 200, 300, 24),
                main,
                6,
            );
            let mut message = MSG::default();
            while GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
    });
    let mut handle = 0;
    soon("the window is there", || {
        let mine = desk::windows().unwrap().into_iter().find(|one| one.title == title);
        handle = mine.map_or(0, |one| one.handle);
        handle != 0
    });
    (thread, handle)
}

fn soon(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !is_so() {
        assert!(begun.elapsed() < Duration::from_secs(8), "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Wine has only a part of UI Automation.
fn is_wine() -> bool {
    // SAFETY: it only asks for a name.
    unsafe {
        let ntdll = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()).is_some()
    }
}

#[test]
fn the_parts_of_a_window_are_seen_and_used() {
    if is_wine() {
        println!("Wine cannot read the parts of a window: nothing was tested.");
        return;
    }
    let _alone = ALONE.lock();
    PRESSED.store(0, Ordering::SeqCst);
    let title = "JARVIS steering parts";
    let (thread, handle) = window(title);
    let begun = Instant::now();
    let inside = elements::inside(Some(handle)).unwrap();
    println!("{inside:#?}\nread in {:?}", begun.elapsed());
    assert_eq!(inside.title, title);
    let named = |name: &str| inside.elements.iter().find(|one| one.name == name || one.value == name);
    let button = named("Press me").expect("the button");
    assert_eq!(
        (button.kind.as_str(), button.enabled, button.password),
        ("Button", true, false)
    );
    let known = |one: &elements::Element| Known {
        window: handle,
        id: one.id.clone(),
        name: one.name.clone(),
        kind: one.kind.clone(),
    };
    assert!(
        !inside.elements.iter().any(|one| one.value.contains("secret")),
        "a password is not told"
    );

    // Only GitHub's Windows can try this, and slowly: all that is wrong is said at once.
    let mut wrong = Vec::new();
    let mut is = |what: &str, now: String, wanted: &str| {
        if !now.contains(wanted) {
            wrong.push(format!("{what}: {now}, and not {wanted}"));
        }
    };
    let act = |known: &Known, act: elements::Act| match elements::act(known, &act) {
        Ok(did) => format!("{}, open {}, holds {}", did.did, did.window_open, did.holds),
        Err(why) => why.to_string(),
    };
    is(
        "the button",
        act(&known(button), elements::Act::Press),
        "invoked, open true",
    );
    soon("the button was pressed", || PRESSED.load(Ordering::SeqCst) == 1);
    let tick = named("Tick me").expect("the tick");
    is(
        "the tick",
        act(&known(tick), elements::Act::Press),
        "toggled, open true",
    );
    // SAFETY: it only asks.
    let ticked = unsafe { SendDlgItemMessageW(handle as HWND, 2, BM_GETCHECK, 0, 0) };
    is("ticked", ticked.to_string(), "1");
    let fill = |one: &elements::Element, words: &str| act(&known(one), elements::Act::Fill(words.into()));
    let fields: Vec<_> = inside.elements.iter().filter(|one| one.class_name == "Edit").collect();
    assert_eq!(fields.len(), 4);
    is("a field", fill(fields[0], "new é ✓"), "holds true");
    is("a password", fill(fields[1], "x"), "password");
    is("many lines", fill(fields[2], "one\ntwo"), "holds true");
    is("a fixed field", fill(fields[3], "x"), "read-only");
    println!("the focus: {}", act(&known(fields[0]), elements::Act::Focus));
    // Another one in its place is not touched.
    let mut other = known(button);
    other.name = "Delete all".into();
    let changed = "It changed since JARVIS looked: ";
    is(
        "another name",
        act(&other, elements::Act::Press),
        &format!("{changed}its name is different now."),
    );
    other.kind = "Edit".into();
    is(
        "another kind",
        act(&other, elements::Act::Press),
        &format!("{changed}it is now a Button."),
    );
    other.id = "1.2.3".into();
    is(
        "gone",
        act(&other, elements::Act::Press),
        "The element is no longer there.",
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(PRESSED.load(Ordering::SeqCst), 1);
    desk::act(handle, desk::Act::Close).unwrap();
    thread.join().unwrap();
    assert!(elements::inside(Some(handle)).is_err());
}

/// What a field of the window holds, asked of itself.
fn holds(window: u64, field: i32) -> String {
    let mut text = [0_u16; 200];
    // SAFETY: the place has 200 signs.
    let n = unsafe { GetDlgItemTextW(window as HWND, field, text.as_mut_ptr(), 200) };
    String::from_utf16_lossy(&text[..n as usize])
}

#[test]
fn a_window_the_mouse_and_the_keyboard_are_worked_with() {
    let _alone = ALONE.lock();
    PRESSED.store(0, Ordering::SeqCst);
    let (thread, handle) = window("JARVIS steering window");
    let state = || desk::state(handle).unwrap();
    desk::act(handle, desk::Act::Minimize).unwrap();
    soon("minimised", || state().minimized);
    desk::act(handle, desk::Act::Focus).unwrap();
    soon("back on the screen", || !state().minimized);
    desk::act(handle, desk::Act::Maximize).unwrap();
    soon("maximised", || state().maximized);
    // A size leaves the place as it is, and a place the size. One that fills the screen goes back first.
    let is_at = || {
        let mut at = RECT::default();
        // SAFETY: it only fills the four numbers.
        unsafe { GetWindowRect(handle as HWND, &raw mut at) };
        (at.left, at.top, at.right - at.left, at.bottom - at.top)
    };
    let (width, height) = (500, 400);
    desk::act(handle, desk::Act::Size { width, height }).unwrap();
    soon("resized", || !state().maximized && (is_at().2, is_at().3) == (500, 400));
    desk::act(handle, desk::Act::Move { x: 40, y: 50 }).unwrap();
    soon("moved", || is_at() == (40, 50, 500, 400));
    desk::act(handle, desk::Act::Size { width: 520, height }).unwrap();
    soon("resized where it is", || is_at() == (40, 50, 520, 400));
    desk::act(handle, desk::Act::Focus).unwrap();
    let begun = Instant::now();
    while !state().in_front && begun.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("in front: {}", state().in_front);

    // A picture is a PNG of the size that is told.
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("steering-{}.png", std::process::id()));
    for of in [picture::Of::Screens, picture::Of::WindowInFront] {
        let (wide, high) = picture::save(of, &file).unwrap();
        let png = std::fs::read(&file).unwrap();
        let four = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        println!("{of:?}: {wide} x {high}, {} bytes", png.len());
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n") && (four(16), four(20)) == (wide, high) && wide > 0);
    }
    if std::env::var_os("JARVIS_KEEP_PICTURE").is_none() {
        let _ = std::fs::remove_file(&file);
    }

    // They go to the window in front.
    if state().in_front {
        let place = |x: i32, y: i32| {
            let mut at = POINT { x, y };
            // SAFETY: it only changes the two numbers.
            unsafe { ClientToScreen(handle as HWND, &raw mut at) };
            (at.x, at.y)
        };
        let to = |(x, y): (i32, i32)| input::go(x, y).unwrap();
        to(place(60, 25));
        input::click(Button::Left).unwrap();
        soon("the click pressed the button", || PRESSED.load(Ordering::SeqCst) == 1);
        to(place(100, 62));
        input::click(Button::Left).unwrap();
        // An old field does not know Ctrl+A.
        input::press(&[Key::named("home").unwrap()]).unwrap();
        input::press(&[Key::named("shift").unwrap(), Key::named("end").unwrap()]).unwrap();
        input::write("tea é {+}").unwrap();
        input::press(&[Key::named("backspace").unwrap()]).unwrap();
        soon("the field holds what was typed", || holds(handle, 3) == "tea é {+");
        to(place(100, 150));
        input::click(Button::Left).unwrap();
        input::press(&[Key::named("ctrl").unwrap(), Key::named("end").unwrap()]).unwrap();
        input::write("\r\nmore\tx").unwrap();
        soon("a new line is one", || holds(handle, 5).starts_with("many\r\nmore"));
        input::drag(place(20, 150), place(60, 150)).unwrap();
        input::wheel(-120).unwrap();
        input::click(Button::Right).unwrap();
        input::press(&[Key::named("esc").unwrap()]).unwrap();
    }
    let why = input::go(-90_000, 5).unwrap_err().to_string();
    assert_eq!(why, "There is no place -90000, 5 on a screen.");
    if let Some(keys) = input::sign('?') {
        println!("\"?\" is {keys:?}");
        assert!(!keys.is_empty() && !keys.last().unwrap().is_held());
    }

    // Closed, and then there is nothing to do any more.
    desk::act(handle, desk::Act::Close).unwrap();
    thread.join().unwrap();
    assert!(!state().exists);
    let why = desk::act(handle, desk::Act::Focus).unwrap_err().to_string();
    assert_eq!(why, "The window is gone.");
}

#[test]
fn the_clipboard_gives_back_what_it_got() {
    let before = clip::read().unwrap();
    for text in ["tea é ✓\r\nand more", "x"] {
        clip::write(text).unwrap();
        assert_eq!(clip::read().unwrap().as_deref(), Some(text));
    }
    if let Some(before) = before {
        clip::write(&before).unwrap();
    }
}

#[test]
fn a_program_is_ended_only_when_it_is_the_one() {
    let mut child = std::process::Command::new("cmd.exe")
        .args(["/c", "pause"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mine = || {
        programs::all()
            .unwrap()
            .into_iter()
            .find(|one| one.process == child.id())
    };
    let one = mine().expect("it runs");
    assert!(one.name.eq_ignore_ascii_case("cmd"), "{one:?}");
    let why = programs::end(child.id(), "notepad").unwrap_err().to_string();
    assert!(why.ends_with("is another program now"), "{why}");
    assert!(child.try_wait().unwrap().is_none());
    assert!(programs::end(child.id(), "CMD").unwrap());
    assert!(child.wait().unwrap().code() == Some(1));
    let why = programs::service("no such service of JARVIS", true)
        .unwrap_err()
        .to_string();
    assert!(why.starts_with("Open"), "{why}");
}
