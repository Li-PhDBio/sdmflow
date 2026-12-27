use super::*;
use sdmflow_desktop::atlas::{Atlas, Frame, Kind, Viewport};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};

use super::layout::{rect, Rect};

/// 工具栏按逻辑像素排列，只有地图本身随可用区域等比缩放。
#[derive(Clone, Copy)]
pub(super) struct Geometry {
    tools: [(i32, Rect); 6],
    canvas: Rect,
    width: i32,
    height: i32,
}
impl Geometry {
    pub(super) fn new(width: i32, height: i32) -> Self {
        let slim = width < 884;
        let y = if slim { 55 } else { 14 };
        let left = if slim { 16 } else { 148 };
        let controls = if slim { width - 322 } else { width - 435 };
        let layer_end = if slim { width - 123 } else { controls - 8 };
        let top = y + 45;
        let footer = if slim { 103 } else { 80 };
        Self {
            width,
            height,
            canvas: rect(14, top, width - 28, height - top - footer),
            tools: [
                (105, rect(left, y, layer_end - left, 34)),
                (106, rect(controls, 12, 60, 34)),
                (107, rect(controls + 67, 12, 60, 34)),
                (108, rect(controls + 134, 12, 62, 34)),
                (
                    111,
                    rect(
                        if slim { width - 115 } else { controls + 204 },
                        if slim { 53 } else { 12 },
                        99,
                        34,
                    ),
                ),
                (109, rect(width - 115, 12, 99, 34)),
            ],
        }
    }
    pub(super) fn apply(&self, plan: &mut layout::Plan) {
        plan.controls = self
            .tools
            .iter()
            .map(|&(id, r)| layout::Control { id, r, fixed: true })
            .collect();
        plan.total = 0;
    }
    fn resolution(&self) -> (usize, usize) {
        let (w, h) = (self.canvas.w - 14, self.canvas.h - 14);
        let k = (2_000_000. / (w as f64 * h as f64)).sqrt().min(1.);
        (
            (w as f64 * k).floor().max(1.) as usize,
            (h as f64 * k).floor().max(1.) as usize,
        )
    }
    fn image(&self, w: usize, h: usize) -> Rect {
        let c = self.canvas;
        let scale = ((c.w - 14) as f64 / w as f64).min((c.h - 14) as f64 / h as f64);
        let w = (w as f64 * scale).round().max(1.) as i32;
        let h = (h as f64 * scale).round().max(1.) as i32;
        rect(c.x + (c.w - w) / 2, c.y + (c.h - h) / 2, w, h)
    }
    fn probe(&self, x: i32, y: i32, w: usize, h: usize) -> Option<(usize, usize)> {
        let r = self.image(w, h);
        if x < r.x || x >= r.right() || y < r.y || y >= r.bottom() {
            return None;
        }
        let at = |i: i32, n: i32, count: usize| {
            ((2 * i + 1) as usize * count / (2 * n) as usize).min(count - 1)
        };
        Some((at(x - r.x, r.w, w), at(y - r.y, r.h, h)))
    }
}

pub(super) struct Browser {
    geometry: Geometry,
    index: Atlas,
    selected: usize,
    view: Viewport,
    worker: Option<JoinHandle<Result<Frame, String>>>,
    frame: Option<Frame>,
    queued: bool,
    drag: Option<(i32, i32)>,
    cursor: Option<(i32, i32)>,
    error: Option<String>,
}
impl Browser {
    pub(super) fn is_ready(&self) -> bool {
        self.frame.is_some() && self.worker.is_none() && !self.queued
    }
    pub(super) fn resize(&mut self, g: Geometry) {
        if (self.geometry.width, self.geometry.height) != (g.width, g.height) {
            self.geometry = g;
            self.cursor = None;
            self.drag = None;
            self.load();
        }
    }
    fn load(&mut self) {
        if self.worker.is_some() {
            self.queued = true;
            return;
        }
        let path = self.index.entries[self.selected].path.clone();
        let view = self.view;
        let (width, height) = self.geometry.resolution();
        self.error = None;
        self.queued = false;
        self.worker = Some(std::thread::spawn(move || {
            view.read(&path, width, height).map_err(|e| e.to_string())
        }));
    }
    pub(super) fn poll(&mut self) -> bool {
        if !self.worker.as_ref().is_some_and(|job| job.is_finished()) {
            return false;
        }
        if let Some(job) = self.worker.take() {
            let result = job.join();
            if self.queued {
                self.load()
            } else {
                match result {
                    Ok(Ok(frame)) => self.frame = Some(frame),
                    Ok(Err(e)) => {
                        self.error = Some(e);
                        self.frame = None;
                    }
                    Err(_) => {
                        self.error = Some("地图读取失败".into());
                        self.frame = None;
                    }
                }
            }
        }
        true
    }
    fn local(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let frame = self.frame.as_ref()?;
        self.geometry.probe(x, y, frame.width, frame.height)
    }
    pub(super) unsafe fn paint(&self, dc: HDC) {
        let (ink, gray, _) = render::map_colors();
        let g = self.geometry;
        let c = g.canvas;
        render::tx(dc, rect(17, 12, 116, 34), "地图查看器", 18, true, ink, 0);
        render::card(dc, c);
        let name = &self.index.entries[self.selected].name;
        if self.worker.is_some() || self.frame.is_none() {
            let message = if self.worker.is_some() {
                format!("正在读取  {name}")
            } else {
                self.error.clone().unwrap_or_else(|| "未选择图层".into())
            };
            render::tx(
                dc,
                rect(c.x + 14, c.y + c.h / 2 - 20, c.w - 28, 50),
                &message,
                15,
                true,
                ink,
                DT_CENTER | DT_WORDBREAK,
            );
            return;
        }
        let Some(view) = &self.frame else {
            return;
        };
        let (w, h) = (view.width as i32, view.height as i32);
        let dest = g.image(view.width, view.height);
        let mut bmp = BITMAPINFO::default();
        bmp.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmp.bmiHeader.biWidth = w;
        bmp.bmiHeader.biHeight = -h;
        bmp.bmiHeader.biPlanes = 1;
        bmp.bmiHeader.biBitCount = 32;
        StretchDIBits(
            dc,
            dest.x,
            dest.y,
            dest.w,
            dest.h,
            0,
            0,
            w,
            h,
            view.pixels.as_ptr().cast(),
            &bmp,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        let shape = view.shape();
        let y = c.bottom() + 5;
        let narrow = g.width < 884;
        let shape_text = format!(
            "{} × {}  像元    EPSG:4326    {:.1}×",
            shape.0, shape.1, self.view.zoom
        );
        render::tx(
            dc,
            rect(18, y, if narrow { g.width - 36 } else { 345 }, 24),
            &shape_text,
            14,
            true,
            ink,
            0,
        );
        let legend = match view.kind {
            Kind::Change => {
                "红  丧失      绿  持续适生      米色  持续不适生      黄  新增".to_string()
            }
            Kind::Binary => "浅黄  0      深绿  1".to_string(),
            _ => match (view.min, view.max) {
                (Some(lo), Some(hi)) => {
                    format!("浅黄  {lo:.4}         深绿  {hi:.4}     /     灰色为无数据")
                }
                _ => "窗口中没有有效像元".to_string(),
            },
        };
        let line = if narrow {
            rect(18, y + 24, g.width - 36, 22)
        } else {
            rect(369, y, g.width - 389, 24)
        };
        render::tx(
            dc,
            line,
            &legend,
            13,
            false,
            gray,
            if narrow { 0 } else { DT_RIGHT },
        );
        let probe = self
            .cursor
            .and_then(|(x, y)| self.local(x, y))
            .and_then(|(x, y)| view.probe(x, y));
        let hint = if let Some(q) = probe {
            let v = q
                .value
                .map(|v| format!("{v:.7}"))
                .unwrap_or_else(|| "NoData".into());
            format!(
                "行 {}　列 {}　经度 {:.6}　纬度 {:.6}　像元值 {v}",
                q.row + 1,
                q.col + 1,
                q.lon,
                q.lat
            )
        } else {
            format!(
                "滚轮缩放，拖动平移，悬停读取像元   ·   {} / {}",
                self.selected + 1,
                self.index.entries.len()
            )
        };
        let mut footer = rect(14, g.height - 49, g.width - 28, 42);
        if narrow {
            footer.y += 2;
        }
        render::card(dc, footer);
        render::tx(
            dc,
            rect(footer.x + 10, footer.y + 3, footer.w - 20, 37),
            &hint,
            if narrow { 13 } else { 14 },
            false,
            ink,
            if narrow { DT_WORDBREAK } else { 0 },
        );
    }
}

pub(super) unsafe fn action(hwnd: HWND, id: usize) -> Result<(), String> {
    if id == 104 || id == 110 {
        let folder = if id == 110 {
            let files = choose(hwnd, 110);
            let Some(path) = files.first() else {
                return Ok(());
            };
            path.parent().ok_or("图层目录无效")?.to_owned()
        } else {
            APP.with(|a| a.borrow().output.clone())
                .ok_or("先打开一个有结果的工程，或从文件选择地图。")?
        };
        let index = Atlas::scan(&folder).map_err(|e| e.to_string())?;
        if index.entries.is_empty() {
            return Err("该项目没有可显示的 GeoTIFF 结果".into());
        }
        let combo = GetDlgItem(hwnd, 105);
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
        for entry in &index.entries {
            if SendMessageW(combo, CB_ADDSTRING, 0, wide(&entry.name).as_ptr() as isize) < 0 {
                return Err("无法显示完整图层列表".into());
            }
        }
        SendMessageW(combo, CB_SETCURSEL, 0, 0);
        let geometry = APP.with(|a| {
            let s = a.borrow();
            Geometry::new(s.ui.plan.width, s.ui.plan.height)
        });
        overlay::reset(hwnd);
        let mut b = Browser {
            geometry,
            index,
            selected: 0,
            view: Viewport::default(),
            worker: None,
            frame: None,
            queued: false,
            error: None,
            drag: None,
            cursor: None,
        };
        b.load();
        APP.with(|a| a.borrow_mut().atlas = Some(b));
        return Ok(());
    }
    if id == 109 {
        if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() == hwnd {
            ReleaseCapture();
        }
        APP.with(|a| a.borrow_mut().atlas = None);
        return Ok(());
    }
    let pos = SendMessageW(GetDlgItem(hwnd, 105), CB_GETCURSEL, 0, 0) as usize;
    let selected = APP.with(|a| {
        let mut s = a.borrow_mut();
        let b = s.atlas.as_mut()?;
        match id {
            105 if pos < b.index.entries.len() => {
                b.selected = pos;
                b.frame = None;
            }
            106 => b.view.zoom_at(2., 0.5, 0.5),
            107 => b.view.zoom_at(0.5, 0.5, 0.5),
            108 => b.view = Viewport::default(),
            111 => {
                b.selected = (b.selected + 1) % b.index.entries.len();
                b.frame = None;
            }
            _ => return None,
        }
        b.load();
        Some(b.selected)
    });
    if let Some(i) = selected {
        SendMessageW(GetDlgItem(hwnd, 105), CB_SETCURSEL, i, 0);
    }
    Ok(())
}

pub(super) unsafe fn on_mouse(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) {
    let mut pt = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    if msg == WM_MOUSEWHEEL {
        ScreenToClient(hwnd, &mut pt);
    }
    let capture = APP.with(|a| {
        let mut s = a.borrow_mut();
        let dpi = s.ui.dpi.max(96);
        pt.x = ((pt.x as f64 * 96.) / dpi as f64).floor() as i32;
        pt.y = ((pt.y as f64 * 96.) / dpi as f64).floor() as i32;
        let Some(b) = s.atlas.as_mut() else {
            return false;
        };
        b.cursor = Some((pt.x, pt.y));
        if msg == WM_LBUTTONUP {
            if let (Some((x, y)), Some(f)) = (b.drag.take(), b.frame.as_ref()) {
                let dest = b.geometry.image(f.width, f.height);
                b.view.pan(
                    (x - pt.x) as f64 / dest.w as f64,
                    (y - pt.y) as f64 / dest.h as f64,
                );
                if x != pt.x || y != pt.y {
                    b.load()
                }
            }
        } else if let Some((x, y)) = b.local(pt.x, pt.y) {
            if msg == WM_LBUTTONDOWN {
                b.drag = Some((pt.x, pt.y));
                return true;
            }
            if msg == WM_MOUSEWHEEL {
                if let Some(f) = b.frame.as_ref() {
                    b.view.zoom_at(
                        if ((w >> 16) as i16) > 0 {
                            1.5
                        } else {
                            1. / 1.5
                        },
                        x as f64 / f.width as f64,
                        y as f64 / f.height as f64,
                    );
                    b.load()
                }
            }
        }
        false
    });
    if capture {
        SetCapture(hwnd);
    }
    if msg == WM_LBUTTONUP {
        ReleaseCapture();
    }
    let mut info = RECT::default();
    GetClientRect(hwnd, &mut info);
    info.top = info.bottom
        - desk::px(
            56,
            windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as i32,
        );
    InvalidateRect(hwnd, if msg == WM_MOUSEMOVE { &info } else { null() }, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toolbar_and_map_fit_even_short_windows() {
        for (width, height) in [
            (456, 320),
            (485, 352),
            (768, 520),
            (990, 642),
            (1440, 350),
            (1440, 820),
            (3840, 2100),
        ] {
            let g = Geometry::new(width, height);
            let area = g.canvas;
            assert!(area.w >= 410 && area.h >= 100);
            assert!(area.bottom() <= height - 60);
            for (i, (id, r)) in g.tools.iter().enumerate() {
                assert!(
                    r.h >= 32 && r.x >= 0 && r.right() <= width && r.y >= 0 && r.bottom() < area.y,
                    "{id} @ {width}"
                );
                for (_, q) in &g.tools[..i] {
                    assert!(
                        r.right() <= q.x
                            || q.right() <= r.x
                            || r.bottom() <= q.y
                            || q.bottom() <= r.y
                    );
                }
            }
            let (w, h) = g.resolution();
            assert!(w * h <= 2_000_000);
            for (x, y) in [(120, 47), (260, 430), (450, 450)] {
                let r = g.image(x, y);
                assert!(
                    r.x >= area.x
                        && r.right() <= area.right()
                        && r.y >= area.y
                        && r.bottom() <= area.bottom()
                );
                assert_eq!(g.probe(r.x - 1, r.y, x, y), None);
                assert_eq!(g.probe(r.right(), r.bottom() - 1, x, y), None);
                assert!(g
                    .probe(r.x + r.w / 2, r.y + r.h / 2, x, y)
                    .is_some_and(|(a, b)| a.abs_diff(x / 2) <= 3 && b.abs_diff(y / 2) <= 3));
            }
        }
    }
}
