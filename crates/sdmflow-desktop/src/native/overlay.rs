//! 统一工作台、长文本及下拉列表的滚动提示。保留原生滚动范围、键盘和读屏接口。
use super::*;
use std::{collections::HashMap, time::Instant};
use windows_sys::Win32::UI::{
    Controls::{
        GetComboBoxInfo, ShowScrollBar, COMBOBOXINFO, EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT,
        EM_GETRECT, EM_LINESCROLL, EM_SETRECTNP, WM_MOUSELEAVE,
    },
    HiDpi::GetDpiForWindow,
    Input::KeyboardAndMouse::{
        GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    },
    Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
};

const FADE_TIMER: usize = 0x5344;
const HOLD: u64 = 900;
const FADE: u64 = 200;
const PAGE: usize = 170;
const MARGIN: i32 = 14;
const LINE_STEP: i32 = 3;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Model {
    pos: i32,
    limit: i32,
    page: i32,
}
#[derive(Clone, Copy, Default, Debug)]
struct Grip {
    start: i32,
    length: i32,
    travel: i32,
    pad: i32,
}
impl Model {
    fn grip(self, height: i32, dpi: i32) -> Grip {
        let pad = desk::px(5, dpi).min(height / 8);
        let track = (height - 2 * pad).max(1);
        let full = i64::from(self.limit) + i64::from(self.page);
        let size = (i64::from(track) * i64::from(self.page) / full.max(1)) as i32;
        // 内容只多出几行时也留出可拖动的距离。
        let length = size
            .max(desk::px(30, dpi))
            .min((track - desk::px(16, dpi)).max(track / 2));
        let travel = (track - length).max(1);
        let start = pad + map(self.pos, self.limit, travel);
        Grip {
            start,
            length,
            travel,
            pad,
        }
    }
}
fn map(value: i32, span: i32, target: i32) -> i32 {
    if span <= 0 {
        return 0;
    }
    ((value.clamp(0, span) as i64 * target as i64 + span as i64 / 2) / span as i64) as i32
}
impl Grip {
    fn position(self, y: i32, anchor: i32, limit: i32) -> i32 {
        map(y - anchor - self.pad, self.travel, limit)
    }
    fn contains(self, y: i32) -> bool {
        (self.start..self.start + self.length).contains(&y)
    }
}
#[derive(Default, Clone, Copy)]
struct State {
    last: Option<Instant>,
    anchor: Option<i32>,
    owns_capture: bool,
    over: bool,
    remainder: i32,
    model: Model,
    pointer: Option<(i32, i32)>,
}
fn opacity(age: u64, dragging: bool) -> f64 {
    if dragging || age <= HOLD {
        return 1.;
    }
    let t = ((age - HOLD) as f64 / FADE as f64).min(1.);
    1. - t * t * (3. - 2. * t)
}
impl State {
    fn alpha(self) -> f64 {
        self.last.map_or(0., |t| {
            opacity(t.elapsed().as_millis() as u64, self.anchor.is_some())
        })
    }
}
// 原生消息允许同步重入，只在读写小块状态时持有借用。
thread_local! {static STATES:RefCell<HashMap<usize,State>>=RefCell::new(HashMap::new());}
fn state(c: HWND) -> State {
    STATES.with(|s| s.borrow().get(&(c as usize)).copied().unwrap_or_default())
}
fn change(c: HWND, f: impl FnOnce(&mut State)) {
    STATES.with(|s| f(s.borrow_mut().entry(c as usize).or_default()))
}
fn editor(id: usize) -> bool {
    matches!(id, 118 | 163)
}
unsafe fn bounds(c: HWND) -> RECT {
    let mut r = RECT::default();
    GetClientRect(c, &mut r);
    r
}
unsafe fn dpi(c: HWND) -> i32 {
    GetDpiForWindow(c).max(96) as i32
}
unsafe fn model(c: HWND, id: usize) -> Model {
    if id == PAGE {
        return APP.with(|a| {
            a.try_borrow()
                .map(|s| {
                    let u = &s.ui;
                    Model {
                        pos: u.scroll,
                        limit: u.plan.limit(),
                        page: u.plan.bottom - u.plan.top,
                    }
                })
                .unwrap_or_default()
        });
    }
    let (pos, lines, height, line) = if editor(id) {
        let mut r = RECT::default();
        SendMessageW(c, EM_GETRECT, 0, (&mut r as *mut RECT) as isize);
        let dc = GetDC(c);
        let font = SendMessageW(c, WM_GETFONT, 0, 0);
        let prev = SelectObject(dc, font as HGDIOBJ);
        let mut tm = TEXTMETRICW::default();
        GetTextMetricsW(dc, &mut tm);
        SelectObject(dc, prev);
        ReleaseDC(c, dc);
        (
            SendMessageW(c, EM_GETFIRSTVISIBLELINE, 0, 0),
            SendMessageW(c, EM_GETLINECOUNT, 0, 0),
            r.bottom - r.top,
            tm.tmHeight,
        )
    } else {
        (
            SendMessageW(c, LB_GETTOPINDEX, 0, 0),
            SendMessageW(c, LB_GETCOUNT, 0, 0),
            bounds(c).bottom,
            SendMessageW(c, LB_GETITEMHEIGHT, 0, 0) as i32,
        )
    };
    let page = (height / line.max(1)).max(1);
    let limit = (lines as i32 - page).max(0);
    Model {
        pos: (pos as i32).clamp(0, limit),
        limit,
        page,
    }
}
unsafe fn cancel(c: HWND) {
    KillTimer(c, FADE_TIMER);
    let owned = state(c).owns_capture;
    change(c, |s| *s = State::default());
    if owned && GetCapture() == c {
        ReleaseCapture();
    }
}
pub(super) unsafe fn reset(hwnd: HWND) {
    for id in [170, 118, 163] {
        let c = GetDlgItem(hwnd, id);
        if !c.is_null() {
            cancel(c);
        }
    }
}
unsafe fn reveal(c: HWND, m: Model) {
    if m.limit <= 0 {
        return;
    }
    change(c, |s| {
        s.last = Some(Instant::now());
        s.model = m;
    });
    SetTimer(c, FADE_TIMER, HOLD as u32, None);
}
pub(super) unsafe fn pulse(hwnd: HWND) {
    let c = GetDlgItem(hwnd, PAGE as i32);
    let m = model(c, PAGE);
    if m.limit > 0 {
        reveal(c, m);
        InvalidateRect(c, null(), 0);
    }
}
unsafe fn strip(c: HWND, id: usize) -> RECT {
    let mut area = bounds(c);
    if id != PAGE {
        area.left = (area.right - desk::px(MARGIN, dpi(c))).max(0);
    }
    area
}
unsafe fn invalidate(c: HWND, id: usize) {
    InvalidateRect(c, &strip(c, id), 0);
}
fn mix(bg: u32, fg: u32, t: f64) -> u32 {
    let c = |k: u32| {
        let a = ((bg >> k) & 255) as f64;
        let b = ((fg >> k) & 255) as f64;
        (a + (b - a) * t).round() as u32
    };
    (c(0) << 16) | (c(8) << 8) | c(16)
}
unsafe fn draw(c: HWND, id: usize, dc: HDC) {
    if dc.is_null() {
        return;
    }
    let s = state(c);
    let main = id == PAGE;
    let alpha = s.alpha();
    if !main && alpha == 0. {
        return;
    }
    let m = model(c, id);
    let area = strip(c, id);
    let width = area.right - area.left;
    let height = area.bottom;
    if width < 1 || height < 1 {
        return;
    }
    let (bg, fg) = render::scroll_colors(main);
    if alpha == 0. || m.limit <= 0 || height < 8 {
        if main {
            panel(dc, area.left, 0, width, height, bg);
        }
        return;
    }
    let scale = dpi(c);
    let grip = m.grip(height, scale);
    let hover = s.over || s.anchor.is_some();
    let radius = desk::px(if hover { 8 } else { 5 }, scale).min(width - 1) as f64 / 2.;
    let x = width as f64 / 2.;
    let level = if s.anchor.is_some() {
        0.82
    } else if hover {
        0.71
    } else {
        0.49
    };
    // 在设备像素上计算圆角边缘覆盖率，直接绘制一条窄位图。
    let mut pixels = vec![mix(bg, fg, 0.); (height * width) as usize];
    for y in grip.start..(grip.start + grip.length).min(height) {
        let dy = (y - grip.start).min(grip.start + grip.length - 1 - y) as f64 + 0.5;
        let sy = (radius - dy).max(0.);
        for i in 0..width {
            let sx = i as f64 + 0.5 - x;
            let coverage = (radius + 0.5 - (sx * sx + sy * sy).sqrt()).clamp(0., 1.);
            pixels[(y * width + i) as usize] = mix(bg, fg, coverage * alpha * level);
        }
    }
    let mut bmp = BITMAPINFO::default();
    bmp.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmp.bmiHeader.biWidth = width;
    bmp.bmiHeader.biHeight = -height;
    bmp.bmiHeader.biPlanes = 1;
    bmp.bmiHeader.biBitCount = 32;
    StretchDIBits(
        dc,
        area.left,
        0,
        width,
        height,
        0,
        0,
        width,
        height,
        pixels.as_ptr().cast(),
        &bmp,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
unsafe fn tick(c: HWND, id: usize) {
    let s = state(c);
    KillTimer(c, FADE_TIMER);
    if s.anchor.is_some() {
        return;
    }
    let Some(t) = s.last else { return };
    let age = t.elapsed().as_millis() as u64;
    if age >= HOLD + FADE {
        change(c, |s| {
            s.last = None;
            s.over = false;
        });
        InvalidateRect(c, &strip(c, id), 1);
        return;
    } else {
        SetTimer(c, FADE_TIMER, HOLD.saturating_sub(age).max(16) as u32, None);
    }
    invalidate(c, id)
}
unsafe fn set(c: HWND, id: usize, m: Model, target: i32) {
    let target = target.clamp(0, m.limit);
    if target != m.pos {
        if id == PAGE {
            desk::scroll(GetParent(c), SB_THUMBTRACK, target);
        } else if editor(id) {
            SendMessageW(c, EM_LINESCROLL, 0, (target - m.pos) as isize);
        } else {
            SendMessageW(c, LB_SETTOPINDEX, target as usize, 0);
        }
    }
    reveal(c, model(c, id));
    invalidate(c, id);
}
unsafe fn wheel(c: HWND, id: usize, delta: i32) {
    let m = model(c, id);
    if id == PAGE {
        desk::scroll(GetParent(c), -1, delta);
        return;
    }
    let blocked = m.limit == 0 || delta > 0 && m.pos == 0 || delta < 0 && m.pos == m.limit;
    if blocked {
        change(c, |s| s.remainder = 0);
        if editor(id) {
            desk::scroll(GetParent(c), -1, delta);
        }
        return;
    }
    let total = state(c).remainder + delta * LINE_STEP;
    change(c, |s| s.remainder = total % 120);
    set(c, id, m, m.pos - total / 120);
}
unsafe fn pointer(c: HWND, id: usize, msg: u32, w: WPARAM, l: LPARAM) -> bool {
    let x = l as i16 as i32;
    let y = (l >> 16) as i16 as i32;
    let s = state(c);
    let r = strip(c, id);
    let inside = x >= r.left && x < r.right && y >= 0 && y < r.bottom;
    if !inside && s.anchor.is_none() && !s.over {
        return false;
    }
    if msg == WM_LBUTTONUP && s.anchor.is_none() {
        return false;
    }
    if id != PAGE && msg == WM_MOUSEMOVE && w & 1 != 0 && s.anchor.is_none() {
        return false;
    }
    let m = model(c, id);
    if m.limit == 0 {
        return false;
    }
    let rect = m.grip(r.bottom, dpi(c));
    if msg == WM_LBUTTONUP {
        change(c, |s| {
            s.anchor = None;
            s.owns_capture = false;
            s.over = inside;
        });
        if s.owns_capture && GetCapture() == c {
            ReleaseCapture();
        }
        reveal(c, m);
        invalidate(c, id);
        return true;
    }
    if let Some(anchor) = s.anchor {
        set(c, id, m, rect.position(y, anchor, m.limit));
        return true;
    }
    if !inside {
        change(c, |s| {
            s.over = false;
            s.pointer = None;
        });
        invalidate(c, id);
        return false;
    }
    if msg == WM_MOUSEMOVE && s.pointer == Some((x, y)) {
        return true;
    }
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: c,
        dwHoverTime: 0,
    };
    TrackMouseEvent(&mut track);
    change(c, |v| {
        v.over = true;
        v.pointer = Some((x, y));
    });
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        let anchor = if rect.contains(y) {
            y - rect.start
        } else {
            rect.length / 2
        };
        // 弹出的列表本身通常已持有捕获，再次设置会触发系统收起列表。
        let own = GetCapture() != c;
        if own {
            SetCapture(c);
        }
        change(c, |s| {
            s.anchor = Some(anchor);
            s.owns_capture = own;
        });
        set(c, id, m, rect.position(y, anchor, m.limit));
    } else {
        reveal(c, m);
        invalidate(c, id);
    }
    true
}

unsafe fn adjust_inner(c: HWND, id: usize) {
    if editor(id) {
        let mut r = bounds(c);
        let dpi = dpi(c);
        if r.right <= desk::px(48, dpi) || r.bottom <= desk::px(24, dpi) {
            return;
        }
        r.left = desk::px(9, dpi);
        r.right -= desk::px(18, dpi);
        r.top = desk::px(6, dpi);
        r.bottom -= desk::px(5, dpi);
        SendMessageW(c, EM_SETRECTNP, 0, (&r as *const RECT) as isize);
    } else if GetWindowLongW(c, GWL_STYLE) as u32 & WS_VSCROLL != 0 {
        ShowScrollBar(c, SB_VERT, 0);
    }
    let m = model(c, id);
    if m.limit == 0 {
        cancel(c);
    }
    change(c, |s| s.model = m);
}
unsafe extern "system" fn proc(
    c: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _uid: usize,
    id: usize,
) -> LRESULT {
    let main = id == PAGE;
    match msg {
        WM_NCDESTROY => {
            KillTimer(c, FADE_TIMER);
            RemoveWindowSubclass(c, Some(proc), 2);
            STATES.with(|s| s.borrow_mut().remove(&(c as usize)));
            return DefSubclassProc(c, msg, w, l);
        }
        WM_SHOWWINDOW if w == 0 => cancel(c),
        WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS => {
            let current = state(c);
            if current.anchor.is_some() {
                change(c, |s| {
                    s.anchor = None;
                    s.owns_capture = false;
                    s.over = false;
                    s.pointer = None;
                });
                if current.owns_capture && msg != WM_CAPTURECHANGED && GetCapture() == c {
                    ReleaseCapture();
                }
                reveal(c, model(c, id));
                invalidate(c, id);
            }
        }
        WM_MOUSELEAVE => {
            change(c, |s| {
                s.over = false;
                s.pointer = None;
            });
            if state(c).last.is_some() {
                invalidate(c, id);
            }
        }
        WM_MOUSEWHEEL => {
            wheel(c, id, (w >> 16) as i16 as i32);
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_MOUSEMOVE
            if pointer(c, id, msg, w, l) =>
        {
            return 0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE if main => return 0,
        WM_TIMER if w == FADE_TIMER => {
            tick(c, id);
            return 0;
        }
        WM_ERASEBKGND if main => return 1,
        WM_PAINT | WM_PRINTCLIENT | WM_PRINT if main => {
            let mut ps = PAINTSTRUCT::default();
            let dc = if msg == WM_PAINT {
                BeginPaint(c, &mut ps)
            } else {
                w as HDC
            };
            draw(c, id, dc);
            if msg == WM_PAINT {
                EndPaint(c, &ps);
            }
            return 0;
        }
        WM_PAINT | WM_PRINTCLIENT if !main => {
            let v = DefSubclassProc(c, msg, w, l);
            if state(c).last.is_some() {
                let dc = if msg == WM_PAINT { GetDC(c) } else { w as HDC };
                draw(c, id, dc);
                if msg == WM_PAINT {
                    ReleaseDC(c, dc);
                }
            }
            return v;
        }
        _ => {}
    }
    let v = DefSubclassProc(c, msg, w, l);
    if !main {
        match msg {
            WM_SIZE | WM_SETFONT | WM_SETTEXT | WM_SHOWWINDOW if msg != WM_SHOWWINDOW || w != 0 => {
                if msg == WM_SETTEXT {
                    cancel(c);
                }
                adjust_inner(c, id);
            }
            WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_VSCROLL | EM_LINESCROLL | LB_SETTOPINDEX
            | LB_SETCURSEL | WM_PASTE | WM_CUT | WM_UNDO | WM_LBUTTONUP => {
                let m = model(c, id);
                if m.pos != state(c).model.pos && IsWindowVisible(c) != 0 {
                    reveal(c, m);
                    invalidate(c, id);
                }
                change(c, |s| s.model = m);
            }
            _ => {}
        }
    }
    v
}
pub(super) unsafe fn install(hwnd: HWND) {
    for id in 1..=projection::LAST {
        let c = GetDlgItem(hwnd, id);
        if c.is_null() {
            continue;
        }
        let host = if desk::combo(id) {
            let mut info = COMBOBOXINFO {
                cbSize: size_of::<COMBOBOXINFO>() as u32,
                ..Default::default()
            };
            if GetComboBoxInfo(c, &mut info) == 0 {
                continue;
            }
            info.hwndList
        } else if matches!(id, 118 | 163 | 170) {
            c
        } else {
            continue;
        };
        if !host.is_null() {
            SetWindowSubclass(host, Some(proc), 2, id as usize);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumb_is_bounded_and_dragging_maps_both_edges() {
        for dpi in [96, 120, 144, 192] {
            for (page, limit) in [(92, 20000), (740, 5), (420, 550), (18, 30)] {
                let height = desk::px(320, dpi);
                let mut last = 0;
                for pos in [0, limit / 4, limit / 2, limit] {
                    let grip = Model { page, limit, pos }.grip(height, dpi);
                    assert!(grip.start >= last && grip.start + grip.length <= height - grip.pad);
                    assert!(grip.length >= desk::px(30, dpi));
                    assert_eq!(grip.position(-100, 0, limit), 0);
                    assert_eq!(grip.position(height + 5, 0, limit), limit);
                    assert!(grip.contains(grip.start));
                    last = grip.start;
                }
            }
        }
    }
    #[test]
    fn hide_after_idle_and_keep_grip_visible_during_drag() {
        assert_eq!(State::default().alpha(), 0.);
        assert_eq!(opacity(HOLD, false), 1.);
        assert_eq!(opacity(HOLD + FADE / 2, false), 0.5);
        assert_eq!(opacity(10_000, false), 0.);
        assert_eq!(opacity(10_000, true), 1.);
    }
}
