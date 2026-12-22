use super::*;
use sdmflow_desktop::atlas::{Atlas, Frame, Kind, Viewport};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};

const WIDTH: usize = 920;
const HEIGHT: usize = 410;
const CENTER: (i32, i32) = (493, 352);

pub(super) struct Browser {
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
    fn load(&mut self) {
        if self.worker.is_some() {
            self.queued = true;
            return;
        }
        let path = self.index.entries[self.selected].path.clone();
        let view = self.view;
        self.error = None;
        self.queued = false;
        self.worker = Some(std::thread::spawn(move || {
            view.read(&path, WIDTH, HEIGHT).map_err(|e| e.to_string())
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
        let x = x - CENTER.0 + frame.width as i32 / 2;
        let y = y - CENTER.1 + frame.height as i32 / 2;
        if x < 0 || y < 0 || x >= frame.width as i32 || y >= frame.height as i32 {
            return None;
        }
        Some((x as usize, y as usize))
    }
    pub(super) unsafe fn paint(&self, dc: HDC) {
        let ink = 0x3a2c1b;
        let gray = 0x70665b;
        label(
            dc,
            152,
            19,
            732,
            34,
            19,
            true,
            0xc9ede7,
            "地图查看器     /     滚轮缩放，拖动平移，悬停读取像元",
        );
        panel(dc, 20, 132, 946, 443, 0xffffff);
        let name = &self.index.entries[self.selected].name;
        if self.worker.is_some() {
            label(
                dc,
                65,
                256,
                864,
                56,
                17,
                true,
                ink,
                &format!("正在读取  {name}"),
            );
            return;
        }
        let Some(view) = &self.frame else {
            label(
                dc,
                46,
                235,
                884,
                159,
                16,
                true,
                0x3244ac,
                self.error.as_deref().unwrap_or("未选择图层"),
            );
            return;
        };
        let (w, h) = (view.width as i32, view.height as i32);
        let mut bmp = BITMAPINFO::default();
        bmp.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmp.bmiHeader.biWidth = w;
        bmp.bmiHeader.biHeight = -h;
        bmp.bmiHeader.biPlanes = 1;
        bmp.bmiHeader.biBitCount = 32;
        StretchDIBits(
            dc,
            CENTER.0 - w / 2,
            CENTER.1 - h / 2,
            w,
            h,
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
        label(
            dc,
            28,
            587,
            385,
            25,
            15,
            true,
            ink,
            &format!(
                "{} × {}  像元     EPSG:4326     {:.1}×",
                shape.0, shape.1, self.view.zoom
            ),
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
        label(dc, 426, 586, 538, 27, 14, false, gray, &legend);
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
                "{}   ·   {} / {}     切换图层可对照不同算法和时期。",
                name,
                self.selected + 1,
                self.index.entries.len()
            )
        };
        label(dc, 28, 622, 929, 42, 16, false, ink, &hint);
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
        let mut b = Browser {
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
        for n in 1..=136 {
            let show = (105..=109).contains(&n) || n == 111;
            ShowWindow(GetDlgItem(hwnd, n), if show { SW_SHOW } else { SW_HIDE });
        }
        return Ok(());
    }
    if id == 109 {
        APP.with(|a| a.borrow_mut().atlas = None);
        for n in 1..=136 {
            ShowWindow(
                GetDlgItem(hwnd, n),
                if n <= 54 || n == 104 || n == 110 || n == 127 {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            );
        }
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
        let Some(b) = s.atlas.as_mut() else {
            return false;
        };
        b.cursor = Some((pt.x, pt.y));
        if msg == WM_LBUTTONUP {
            if let (Some((x, y)), Some(f)) = (b.drag.take(), b.frame.as_ref()) {
                b.view.pan(
                    (x - pt.x) as f64 / f.width as f64,
                    (y - pt.y) as f64 / f.height as f64,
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
    let info = RECT {
        left: 24,
        top: 618,
        right: 960,
        bottom: 670,
    };
    InvalidateRect(hwnd, if msg == WM_MOUSEMOVE { &info } else { null() }, 0);
}
