#![cfg(windows)]

use scintilla_editor::{NativeEditor, Palette};
use std::{cell::Cell, rc::Rc, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{InvalidateRect, UpdateWindow},
    UI::WindowsAndMessaging::*,
};

#[allow(dead_code)]
mod constants {
    include!(concat!(env!("OUT_DIR"), "\\constants.rs"));
}
use constants::*;

struct Parent(HWND);

impl Parent {
    fn new() -> Self {
        let window = unsafe { CreateWindowExW(0, w("STATIC").as_ptr(), w("SQL editor test").as_ptr(),
            WS_OVERLAPPEDWINDOW, -32000, -32000, 800, 600, std::ptr::null_mut(),
            std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) };
        assert!(!window.is_null(), "{}", std::io::Error::last_os_error());
        Self(window)
    }

    fn child(&self) -> HWND {
        unsafe {
            let host = FindWindowExW(self.0, std::ptr::null_mut(), w("ER_SQL_EDITOR_HOST").as_ptr(), std::ptr::null());
            assert!(!host.is_null());
            let child = FindWindowExW(host, std::ptr::null_mut(), w("Scintilla").as_ptr(), std::ptr::null());
            assert!(!child.is_null());
            child
        }
    }
}

impl Drop for Parent {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0); }
    }
}

fn w(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn palette() -> Palette {
    Palette { background: 0xffffff, foreground: 0, gutter: 0xffffff, muted: 0x808080,
        selection: 0xe0b080, keyword: 0xff0000, string: 0x0000ff, comment: 0x008000,
        function: 0xff00ff, error: 0x3030dd }
}

fn pump(duration: Duration) {
    let start = Instant::now();
    loop {
        unsafe {
            let mut message = std::mem::zeroed();
            for _ in 0..1000 {
                if PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 { break; }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if start.elapsed() >= duration { break; }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn large_unicode_crlf_and_embedded_null_documents_roundtrip_with_undo() {
    let parent = Parent::new();
    let wakes = Rc::new(Cell::new(0));
    let observed = wakes.clone();
    let editor = NativeEditor::new(parent.0 as usize, move || observed.set(observed.get() + 1)).unwrap();
    let sql = format!("-- \u{00e9}\u{4e2d}\u{1f642}\0\r\n{}", (0..60_000).map(|id| format!("SELECT {id};\r\n")).collect::<String>());
    let start = Instant::now();
    editor.load(&sql).unwrap();
    eprintln!("60K load: {:?}", start.elapsed());
    assert_eq!(editor.text().unwrap(), sql);
    assert!(wakes.get() > 0);
    editor.select(0..sql.len()).unwrap();
    assert_eq!(editor.selection().unwrap(), 0..sql.len());
    editor.replace(0..sql.len(), "SELECT '\u{1f642}';").unwrap();
    assert_eq!(editor.text().unwrap(), "SELECT '\u{1f642}';");
    editor.undo().unwrap();
    assert_eq!(editor.text().unwrap(), sql);
    editor.redo().unwrap();
    assert_eq!(editor.text().unwrap(), "SELECT '\u{1f642}';");
    assert!(editor.replace(9..10, "x").is_err(), "Cannot split a UTF-8 character");
    editor.undo().unwrap();
    assert_eq!(editor.text().unwrap(), sql);
}

#[test]
fn first_paint_and_zoom_only_style_the_visible_part_of_a_large_document() {
    let parent = Parent::new();
    let editor = NativeEditor::new(parent.0 as usize, || {}).unwrap();
    editor.keywords("select from where").unwrap();
    let sql = (0..60_000).map(|id| format!("SELECT {id};\r\n")).collect::<String>();
    editor.load(&sql).unwrap();
    editor.configure(&palette(), 14.0, 1.0).unwrap();
    editor.layout([0, 0, 700, 400]).unwrap();
    unsafe {
        ShowWindow(parent.0, SW_SHOWNOACTIVATE);
        UpdateWindow(parent.0);
    }
    pump(Duration::from_millis(50));
    let child = parent.child();
    let styled = unsafe { SendMessageW(child, SCI_GETENDSTYLED, 0, 0) };
    assert!(styled > 0 && styled < 10_000, "First viewport styled {styled} bytes of {}", sql.len());
    editor.configure(&palette(), 21.0, 1.0).unwrap();
    unsafe { InvalidateRect(child, std::ptr::null(), 0); UpdateWindow(child); }
    let zoom_styled = unsafe { SendMessageW(child, SCI_GETENDSTYLED, 0, 0) };
    assert!(zoom_styled < 10_000, "Zoom styled the full document: {zoom_styled}");
    assert_eq!(editor.text().unwrap(), sql);
}

#[test]
fn software_mouse_selection_continues_scrolling_upward_and_downward() {
    let parent = Parent::new();
    let editor = NativeEditor::new(parent.0 as usize, || {}).unwrap();
    editor.load(&(0..6000).map(|id| format!("SELECT {id};\n")).collect::<String>()).unwrap();
    editor.configure(&palette(), 14.0, 1.0).unwrap();
    editor.layout([0, 0, 700, 400]).unwrap();
    unsafe { ShowWindow(parent.0, SW_SHOWNOACTIVATE); UpdateWindow(parent.0); }
    pump(Duration::from_millis(30));
    let child = parent.child();
    let send = |message, w, l| unsafe { SendMessageW(child, message, w, l) };
    send(SCI_GOTOLINE, 3000, 0);
    send(SCI_SETFIRSTVISIBLELINE, 2980, 0);
    unsafe { UpdateWindow(child); }
    let point = |x: i16, y: i16| ((y as u16 as u32) << 16 | x as u16 as u32) as isize;
    for (outside, direction) in [(-50, -1), (500, 1)] {
        send(SCI_GOTOLINE, 3000, 0);
        send(SCI_SETFIRSTVISIBLELINE, 2980, 0);
        send(WM_LBUTTONDOWN, 1, point(180, 180));
        send(WM_MOUSEMOVE, 1, point(180, outside));
        let first = send(SCI_GETFIRSTVISIBLELINE, 0, 0);
        pump(Duration::from_millis(600));
        let last = send(SCI_GETFIRSTVISIBLELINE, 0, 0);
        send(WM_LBUTTONUP, 0, point(180, outside));
        assert!((last - first) * direction > 5, "Selection autoscroll stalled: {first} -> {last}");
    }
}

#[test]
fn parent_destruction_and_invalid_inputs_are_explicit_errors() {
    assert!(NativeEditor::new(0, || {}).is_err());
    let parent = Parent::new();
    let editor = NativeEditor::new(parent.0 as usize, || {}).unwrap();
    editor.load("SELECT '\u{1f642}';").unwrap();
    assert!(editor.replace(9..10, "x").is_err());
    assert!(editor.decorations(&[0..1000], &[]).is_err());
    assert!(editor.layout([0, 0, -1, 200]).is_err());
    drop(parent);
    assert!(editor.text().is_err());
    assert!(editor.revision().is_err());
}
