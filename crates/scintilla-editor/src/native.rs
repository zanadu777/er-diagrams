use std::{ffi::{CString, c_void}, marker::PhantomData, ops::Range, ptr::NonNull, rc::Rc};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentThreadId,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow}},
};

#[allow(dead_code)]
mod constants {
    include!(concat!(env!("OUT_DIR"), "\\constants.rs"));
}
use constants::*;

#[repr(C)]
struct RawEvent {
    kind: u32,
    position: isize,
}

unsafe extern "C" {
    fn er_editor_create(parent: HWND, wake: extern "C" fn(*mut c_void), user: *mut c_void) -> *mut c_void;
    fn er_editor_destroy(editor: *mut c_void);
    fn er_editor_alive(editor: *const c_void) -> bool;
    fn er_editor_window(editor: *const c_void) -> HWND;
    fn er_editor_send(editor: *mut c_void, message: u32, w: usize, l: isize) -> isize;
    fn er_editor_revision(editor: *const c_void) -> u64;
    fn er_editor_event(editor: *mut c_void, event: *mut RawEvent) -> bool;
    fn er_editor_layout(editor: *mut c_void, x: i32, y: i32, width: i32, height: i32) -> bool;
    fn er_editor_hide(editor: *mut c_void);
    fn er_editor_popup(editor: *mut c_void, items: *const *const u8, count: usize) -> i32;
}

pub enum Event {
    Complete(usize),
    Actions(usize),
    Execute,
    Hover(usize),
    CancelCompletion,
}

pub struct Palette {
    pub background: u32,
    pub foreground: u32,
    pub gutter: u32,
    pub muted: u32,
    pub selection: u32,
    pub keyword: u32,
    pub string: u32,
    pub comment: u32,
    pub function: u32,
    pub error: u32,
}

struct Wake(Box<dyn Fn()>);

fn gutter_image(size: usize, glass: u32, base: u32, error: bool) -> Vec<u8> {
    let mut pixels = vec![0; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let mut rgb = [0.0; 3];
            let mut alpha = 0.0;
            // Supersample in logical icon coordinates, including at fractional display scales.
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = (x as f32 + (sx as f32 + 0.5) / 4.0) * 16.0 / size as f32;
                    let py = (y as f32 + (sy as f32 + 0.5) / 4.0) * 16.0 / size as f32;
                    let radius = ((px - 8.0).powi(2) + (py - 5.5).powi(2)).sqrt();
                    let mut opacity = 0.0;
                    let mut color = glass;
                    if error {
                        let radius = ((px - 8.0).powi(2) + (py - 8.0).powi(2)).sqrt();
                        if radius <= 6.0 { opacity = 1.0; }
                        if (px - 8.0).abs() <= 0.7 && ((4.0..=8.5).contains(&py) || (10.3..=11.7).contains(&py)) {
                            color = 0xffffff;
                        }
                    } else {
                        if (radius <= 4.0 && py <= 8.0)
                            || ((8.0..=11.0).contains(&py) && (px - 8.0).abs() <= 3.2 - (py - 8.0) * 0.4) {
                            opacity = 1.0;
                        }
                        if ((12.0..=13.0).contains(&py) && (px - 8.0).abs() <= 2.0)
                            || ((14.0..=15.0).contains(&py) && (px - 8.0).abs() <= 1.2) {
                            opacity = 1.0;
                            color = base;
                        }
                    }
                    alpha += opacity;
                    for (channel, sum) in rgb.iter_mut().enumerate() {
                        *sum += ((color >> (channel * 8)) & 255) as f32 * opacity;
                    }
                }
            }
            if alpha > 0.0 {
                let at = (y * size + x) * 4;
                for channel in 0..3 { pixels[at + channel] = (rgb[channel] / alpha).round() as u8; }
                pixels[at + 3] = (alpha * 255.0 / 16.0).round() as u8;
            }
        }
    }
    pixels
}

extern "C" fn wake(user: *mut c_void) {
    // The host calls only on its creating UI thread, before NativeEditor drops Wake.
    unsafe { (user.cast::<Wake>().as_ref().expect("native wake callback").0)() }
}

/// A native child editor. It must remain on the thread that owns its parent window.
pub struct NativeEditor {
    handle: NonNull<c_void>,
    _wake: Box<Wake>,
    _thread: PhantomData<Rc<()>>,
}

impl NativeEditor {
    pub fn new(parent: usize, repaint: impl Fn() + 'static) -> Result<Self, String> {
        let parent = parent as HWND;
        // A live same-thread parent is required by both the Win32 and Scintilla APIs.
        unsafe {
            if IsWindow(parent) == 0 || GetWindowThreadProcessId(parent, std::ptr::null_mut()) != GetCurrentThreadId() {
                return Err("The SQL editor requires a live parent window on the current UI thread.".into());
            }
        }
        let mut wake = Box::new(Wake(Box::new(repaint)));
        let handle = NonNull::new(unsafe {
            er_editor_create(parent, self::wake, (&mut *wake as *mut Wake).cast())
        }).ok_or_else(|| format!("Cannot create native SQL editor: {}", std::io::Error::last_os_error()))?;
        let editor = Self { handle, _wake: wake, _thread: PhantomData };
        editor.send(SCI_SETCODEPAGE, SC_CP_UTF8 as usize, 0);
        editor.send(SCI_SETWRAPMODE, SC_WRAP_NONE as usize, 0);
        editor.send(SCI_SETLAYOUTCACHE, SC_CACHE_PAGE as usize, 0);
        editor.send(SCI_SETMODEVENTMASK, (SC_MOD_INSERTTEXT | SC_MOD_DELETETEXT) as usize, 0);
        editor.send(SCI_SETMOUSEDWELLTIME, 500, 0);
        editor.send(SCI_AUTOCSETIGNORECASE, 1, 0);
        editor.send(SCI_AUTOCSETSEPARATOR, 30, 0);
        editor.send(SCI_SETMARGINTYPEN, 0, SC_MARGIN_NUMBER as isize);
        editor.send(SCI_SETMARGINTYPEN, 1, SC_MARGIN_SYMBOL as isize);
        editor.send(SCI_SETMARGINMASKN, 1, 3);
        editor.send(SCI_SETMARGINSENSITIVEN, 1, 1);
        editor.send(SCI_SETMARGINWIDTHN, 2, 0);
        editor.send(SCI_INDICSETSTYLE, 8, INDIC_SQUIGGLE as isize);
        editor.send(SCI_SETINDICATORCURRENT, 8, 0);
        Ok(editor)
    }

    fn alive(&self) -> Result<(), String> {
        if unsafe { er_editor_alive(self.handle.as_ptr()) } { Ok(()) }
        else { Err("The native SQL editor's window was destroyed.".into()) }
    }

    fn send(&self, message: u32, w: usize, l: isize) -> isize {
        unsafe { er_editor_send(self.handle.as_ptr(), message, w, l) }
    }

    fn status(&self) -> Result<(), String> {
        let status = self.send(SCI_GETSTATUS, 0, 0);
        if status == SC_STATUS_OK as isize { Ok(()) }
        else {
            self.send(SCI_SETSTATUS, SC_STATUS_OK as usize, 0);
            Err(format!("Native SQL editor operation failed (Scintilla status {status})."))
        }
    }

    pub fn revision(&self) -> Result<u64, String> {
        self.alive()?;
        Ok(unsafe { er_editor_revision(self.handle.as_ptr()) })
    }

    pub fn text(&self) -> Result<String, String> {
        self.alive()?;
        let length = usize::try_from(self.send(SCI_GETLENGTH, 0, 0)).map_err(|_| "Invalid native document length.")?;
        let mut bytes = vec![0; length.checked_add(1).ok_or("SQL document is too large.")?];
        let copied = self.send(SCI_GETTEXT, bytes.len(), bytes.as_mut_ptr() as isize);
        self.status()?;
        if copied != length as isize { return Err("Native SQL editor returned an incomplete document.".into()); }
        bytes.truncate(length);
        String::from_utf8(bytes).map_err(|error| format!("Native SQL editor returned invalid UTF-8: {error}"))
    }

    pub fn load(&self, text: &str) -> Result<(), String> {
        self.alive()?;
        self.send(SCI_SETUNDOCOLLECTION, 0, 0);
        self.send(SCI_CLEARALL, 0, 0);
        self.send(SCI_ADDTEXT, text.len(), text.as_ptr() as isize);
        self.send(SCI_SETUNDOCOLLECTION, 1, 0);
        self.send(SCI_EMPTYUNDOBUFFER, 0, 0);
        self.send(SCI_SETSAVEPOINT, 0, 0);
        self.send(SCI_GOTOPOS, 0, 0);
        let eol = if text.contains("\r\n") { SC_EOL_CRLF } else { SC_EOL_LF };
        self.send(SCI_SETEOLMODE, eol as usize, 0);
        self.status()
    }

    pub fn replace(&self, range: Range<usize>, replacement: &str) -> Result<(), String> {
        let text = self.text()?;
        if range.start > range.end || !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
            return Err("SQL replacement range is not on document UTF-8 boundaries.".into());
        }
        self.send(SCI_BEGINUNDOACTION, 0, 0);
        self.send(SCI_SETTARGETSTART, range.start, 0);
        self.send(SCI_SETTARGETEND, range.end, 0);
        self.send(SCI_REPLACETARGET, replacement.len(), replacement.as_ptr() as isize);
        self.send(SCI_ENDUNDOACTION, 0, 0);
        self.status()
    }

    pub fn selection(&self) -> Result<Range<usize>, String> {
        self.alive()?;
        Ok(self.send(SCI_GETSELECTIONSTART, 0, 0) as usize..self.send(SCI_GETSELECTIONEND, 0, 0) as usize)
    }

    pub fn select(&self, range: Range<usize>) -> Result<(), String> {
        let text = self.text()?;
        if !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
            return Err("SQL selection is not on document UTF-8 boundaries.".into());
        }
        self.send(SCI_SETSEL, range.start, range.end as isize);
        Ok(())
    }

    pub fn undo(&self) -> Result<(), String> {
        self.alive()?;
        self.send(SCI_UNDO, 0, 0);
        self.status()
    }

    pub fn redo(&self) -> Result<(), String> {
        self.alive()?;
        self.send(SCI_REDO, 0, 0);
        self.status()
    }

    pub fn layout(&self, bounds: [i32; 4]) -> Result<(), String> {
        self.alive()?;
        let [x, y, width, height] = bounds;
        if width < 0 || height < 0 { return Err("Negative native SQL editor dimensions.".into()); }
        if unsafe { er_editor_layout(self.handle.as_ptr(), x, y, width, height) } { Ok(()) }
        else { Err(format!("Cannot position native SQL editor: {}", std::io::Error::last_os_error())) }
    }

    pub fn hide(&self) {
        unsafe { er_editor_hide(self.handle.as_ptr()) }
    }

    pub fn events(&self) -> Result<Vec<Event>, String> {
        self.alive()?;
        let mut events = Vec::new();
        let mut raw = RawEvent { kind: 0, position: 0 };
        while unsafe { er_editor_event(self.handle.as_ptr(), &mut raw) } {
            events.push(match raw.kind {
                1 => Event::Complete(raw.position as usize),
                2 => Event::Actions(raw.position as usize),
                3 => Event::Execute,
                4 => Event::Hover(raw.position as usize),
                5 => Event::CancelCompletion,
                kind => return Err(format!("Unknown native SQL editor event {kind}.")),
            });
        }
        Ok(events)
    }

    pub fn keywords(&self, words: &str) -> Result<(), String> {
        self.alive()?;
        let words = CString::new(words).map_err(|_| "SQL keywords contain a null character.")?;
        self.send(SCI_SETKEYWORDS, 0, words.as_ptr() as isize);
        self.status()
    }

    pub fn configure(&self, palette: &Palette, font_size: f32, scale: f32) -> Result<(), String> {
        self.alive()?;
        if !font_size.is_finite() || font_size <= 0.0 || !scale.is_finite() || scale <= 0.0 {
            return Err("Invalid native SQL editor font size or scaling.".into());
        }
        self.send(SCI_STYLESETFONT, STYLE_DEFAULT as usize, c"Consolas".as_ptr() as isize);
        let dpi = unsafe { GetDpiForWindow(er_editor_window(self.handle.as_ptr())) };
        if dpi == 0 { return Err("Cannot determine native SQL editor display scaling.".into()); }
        self.send(SCI_STYLESETSIZEFRACTIONAL, STYLE_DEFAULT as usize, (font_size * scale * 72.0 / dpi as f32 * 100.0).round() as isize);
        self.send(SCI_STYLESETFORE, STYLE_DEFAULT as usize, palette.foreground as isize);
        self.send(SCI_STYLESETBACK, STYLE_DEFAULT as usize, palette.background as isize);
        self.send(SCI_STYLECLEARALL, 0, 0);
        self.send(SCI_STYLESETFORE, STYLE_LINENUMBER as usize, palette.muted as isize);
        self.send(SCI_STYLESETBACK, STYLE_LINENUMBER as usize, palette.gutter as isize);
        self.send(SCI_SETCARETFORE, palette.foreground as usize, 0);
        self.send(SCI_SETSELBACK, 1, palette.selection as isize);
        self.send(SCI_SETMARGINBACKN, 1, palette.gutter as isize);
        self.send(SCI_CALLTIPSETFORE, palette.foreground as usize, 0);
        self.send(SCI_CALLTIPSETBACK, palette.gutter as usize, 0);
        for (styles, color) in [
            (&[SCE_SQL_WORD, SCE_SQL_WORD2][..], palette.keyword),
            (&[SCE_SQL_STRING, SCE_SQL_CHARACTER, SCE_SQL_QOPERATOR][..], palette.string),
            (&[SCE_SQL_COMMENT, SCE_SQL_COMMENTLINE, SCE_SQL_COMMENTDOC, SCE_SQL_COMMENTLINEDOC][..], palette.comment),
            (&[SCE_SQL_USER1][..], palette.function),
            (&[SCE_SQL_OPERATOR][..], palette.muted),
        ] {
            for style in styles { self.send(SCI_STYLESETFORE, *style as usize, color as isize); }
        }
        let functions = c"count sum avg min max getdate sysdatetime isnull coalesce cast convert db_name object_id newid";
        self.send(SCI_SETKEYWORDS, 4, functions.as_ptr() as isize);
        self.send(SCI_SETPROPERTY, c"lexer.sql.numbersign.comment".as_ptr() as usize, c"0".as_ptr() as isize);
        self.send(SCI_INDICSETFORE, 8, palette.error as isize);
        let width = self.send(SCI_TEXTWIDTH, STYLE_LINENUMBER as usize, c"_0000000".as_ptr() as isize);
        self.send(SCI_SETMARGINWIDTHN, 0, width);
        self.send(SCI_SETMARGINWIDTHN, 1, (22.0 * scale).round() as isize);
        let line_height = self.send(SCI_TEXTHEIGHT, 0, 0) as f32;
        let size = (18.0 * scale).min(line_height).round().clamp(8.0, 256.0) as usize;
        self.send(SCI_RGBAIMAGESETWIDTH, size, 0);
        self.send(SCI_RGBAIMAGESETHEIGHT, size, 0);
        for (marker, color) in [(0, palette.error), (1, 0x008bcd)] {
            let pixels = gutter_image(size, color, palette.muted, marker == 0);
            self.send(SCI_MARKERDEFINERGBAIMAGE, marker, pixels.as_ptr() as isize);
        }
        self.status()
    }

    pub fn decorations(&self, ranges: &[Range<usize>], markers: &[(usize, bool)]) -> Result<(), String> {
        self.alive()?;
        let length = self.send(SCI_GETLENGTH, 0, 0) as usize;
        let lines = self.send(SCI_GETLINECOUNT, 0, 0) as usize;
        if ranges.iter().any(|range| range.start > range.end || range.end > length) {
            return Err("SQL diagnostic range exceeds the native document.".into());
        }
        if markers.iter().any(|(line, _)| *line >= lines) {
            return Err("SQL diagnostic line exceeds the native document.".into());
        }
        self.send(SCI_SETINDICATORCURRENT, 8, 0);
        self.send(SCI_INDICATORCLEARRANGE, 0, length as isize);
        self.send(SCI_MARKERDELETEALL, 0, 0);
        self.send(SCI_MARKERDELETEALL, 1, 0);
        for range in ranges {
            self.send(SCI_INDICATORFILLRANGE, range.start, (range.end - range.start) as isize);
        }
        for &(line, error) in markers {
            self.send(SCI_MARKERADD, line, if error { 0 } else { 1 });
        }
        self.status()
    }

    pub fn completions(&self, prefix_bytes: usize, items: &[String]) -> Result<(), String> {
        self.alive()?;
        if prefix_bytes > self.send(SCI_GETCURRENTPOS, 0, 0) as usize {
            return Err("SQL completion prefix exceeds the current cursor position.".into());
        }
        if items.iter().any(|item| item.contains(['\0', '\u{1e}'])) {
            return Err("SQL completion contains a native list separator or null character.".into());
        }
        if items.is_empty() {
            self.send(SCI_AUTOCCANCEL, 0, 0);
        } else {
            let list = CString::new(items.join("\u{1e}")).map_err(|_| "Invalid native SQL completion list.")?;
            self.send(SCI_AUTOCSHOW, prefix_bytes, list.as_ptr() as isize);
        }
        self.status()
    }

    pub fn tooltip(&self, position: usize, text: &str) -> Result<(), String> {
        self.alive()?;
        if position > self.send(SCI_GETLENGTH, 0, 0) as usize {
            return Err("SQL diagnostic position exceeds the native document.".into());
        }
        let text = CString::new(text).map_err(|_| "SQL diagnostic message contains a null character.")?;
        self.send(SCI_CALLTIPSHOW, position, text.as_ptr() as isize);
        self.status()
    }

    pub fn popup(&self, items: &[String]) -> Result<Option<usize>, String> {
        self.alive()?;
        if items.is_empty() { return Ok(None); }
        let strings = items.iter().map(|item| CString::new(item.as_str()))
            .collect::<Result<Vec<_>, _>>().map_err(|_| "SQL action title contains a null character.")?;
        let pointers = strings.iter().map(|item| item.as_ptr().cast::<u8>()).collect::<Vec<_>>();
        match unsafe { er_editor_popup(self.handle.as_ptr(), pointers.as_ptr(), pointers.len()) } {
            -1 => Ok(None),
            index if index >= 0 && (index as usize) < items.len() => Ok(Some(index as usize)),
            _ => Err(format!("Cannot display SQL actions: {}", std::io::Error::last_os_error())),
        }
    }
}

impl Drop for NativeEditor {
    fn drop(&mut self) {
        unsafe { er_editor_destroy(self.handle.as_ptr()) }
    }
}
