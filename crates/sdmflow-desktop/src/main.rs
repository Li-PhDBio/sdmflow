#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args_os().skip(1);
    if let Some(flag) = args.next() {
        if flag != "--run" {
            std::process::exit(2)
        }
        let (Some(csv), Some(dir)) = (args.next(), args.next()) else {
            std::process::exit(2)
        };
        let layers = args.map(PathBuf::from).collect::<Vec<_>>();
        if sdmflow_desktop::run(csv.as_ref(), &layers, dir.as_ref()).is_err() {
            std::process::exit(1)
        }
        return;
    }
    #[cfg(windows)]
    unsafe {
        native::start()
    }
    #[cfg(not(windows))]
    eprintln!("Windows x64 desktop build required");
}

#[cfg(windows)]
mod native {
    use sdmflow_desktop::Summary;
    use std::{
        cell::RefCell,
        ffi::OsString,
        os::windows::ffi::OsStringExt,
        path::PathBuf,
        ptr::{null, null_mut},
        thread::JoinHandle,
    };
    use windows_sys::Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
    };

    #[derive(Default)]
    struct Screen {
        csv: Option<PathBuf>,
        rasters: Vec<PathBuf>,
        output: Option<PathBuf>,
        result: Option<Summary>,
        task: Option<JoinHandle<Result<Summary, String>>>,
        status: String,
    }

    thread_local! {static APP:RefCell<Screen>=RefCell::new(Screen::default());}
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    unsafe fn choose(hwnd: HWND, multi: bool) -> Vec<PathBuf> {
        let mut buf = vec![0u16; 65536];
        let filter = wide(if multi {
            "GeoTIFF\0*.tif;*.tiff\0"
        } else {
            "CSV\0*.csv\0"
        });
        let title = wide(if multi {
            "选择对齐的环境层，按住 Ctrl 多选"
        } else {
            "选择单一物种的分布点表"
        });
        let mut q = OPENFILENAMEW::default();
        q.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        q.hwndOwner = hwnd;
        q.lpstrFilter = filter.as_ptr();
        q.lpstrTitle = title.as_ptr();
        q.lpstrFile = buf.as_mut_ptr();
        q.nMaxFile = buf.len() as u32;
        q.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | if multi { OFN_ALLOWMULTISELECT } else { 0 };
        if GetOpenFileNameW(&mut q) == 0 {
            return vec![];
        }
        let mut parts = buf
            .split(|x| *x == 0)
            .take_while(|p| !p.is_empty())
            .map(|p| PathBuf::from(OsString::from_wide(p)));
        let Some(base) = parts.next() else {
            return vec![];
        };
        let files = parts.map(|p| base.join(p)).collect::<Vec<_>>();
        if files.is_empty() {
            vec![base]
        } else {
            files
        }
    }

    unsafe fn label(
        dc: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        bold: bool,
        color: u32,
        text: &str,
    ) {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            if bold { 650 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let old = SelectObject(dc, font);
        SetTextColor(dc, color);
        let mut r = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        DrawTextW(
            dc,
            wide(text).as_ptr(),
            -1,
            &mut r,
            DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        DeleteObject(font);
    }
    unsafe fn panel(dc: HDC, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let brush = CreateSolidBrush(color);
        FillRect(
            dc,
            &RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            brush,
        );
        DeleteObject(brush);
    }
    unsafe fn paint(hwnd: HWND, s: &Screen) {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        SetBkMode(dc, TRANSPARENT as i32);
        let ink = 0x382b1b;
        let gray = 0x70675b;
        let teal = 0x635405;
        panel(dc, 0, 0, 1000, 700, 0xf6f7f7);
        panel(dc, 0, 0, 1000, 84, 0x41341c);
        label(
            dc,
            28,
            18,
            820,
            43,
            27,
            true,
            0xffffff,
            "Sdmflow   /   物种分布建模",
        );
        label(
            dc,
            30,
            55,
            850,
            25,
            14,
            false,
            0xe5dfb1,
            "本地工作台     ·     广义线性模型     /     预览版  0.2",
        );
        panel(dc, 24, 104, 356, 389, 0xffffff);
        panel(dc, 396, 104, 496, 389, 0xffffff);
        label(dc, 44, 123, 300, 30, 19, true, ink, "输入数据");
        label(
            dc,
            44,
            156,
            315,
            42,
            14,
            false,
            gray,
            "单物种 CSV 表，包含 species、longitude 和 latitude 三列。每个像元保留一个出现点。",
        );
        label(
            dc,
            44,
            251,
            308,
            24,
            14,
            true,
            teal,
            &s.csv
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or("尚未选择分布点".into()),
        );
        label(
            dc,
            44,
            294,
            311,
            42,
            14,
            false,
            gray,
            "环境层使用相同网格的单波段 GeoTIFF，经纬度坐标 EPSG:4326。按 Ctrl 可多选。",
        );
        label(
            dc,
            44,
            390,
            310,
            36,
            14,
            true,
            teal,
            &format!("已选择 {} 个环境变量", s.rasters.len()),
        );
        label(dc, 416, 123, 390, 31, 19, true, ink, "相对适生性");
        if let Some(r) = &s.result {
            let mut bmp = BITMAPINFO::default();
            bmp.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmp.bmiHeader.biWidth = r.width as i32;
            bmp.bmiHeader.biHeight = -(r.height as i32);
            bmp.bmiHeader.biPlanes = 1;
            bmp.bmiHeader.biBitCount = 32;
            let scale = f64::min(450. / r.width as f64, 224. / r.height as f64);
            let w = ((r.width as f64 * scale) as i32).max(1);
            let h = ((r.height as f64 * scale) as i32).max(1);
            StretchDIBits(
                dc,
                644 - w / 2,
                272 - h / 2,
                w,
                h,
                0,
                0,
                r.width as i32,
                r.height as i32,
                r.preview.as_ptr().cast(),
                &bmp,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            label(
                dc,
                416,
                402,
                455,
                22,
                14,
                false,
                gray,
                "浅黄  低      深绿  高      灰色  无数据        /        预览图",
            );
            label(
                dc,
                416,
                437,
                465,
                44,
                16,
                true,
                teal,
                &format!(
                    "AUC  {:.3}     TSS  {:.3}      出现点 {}     背景点 {}",
                    r.auc, r.tss, r.presences, r.background
                ),
            );
        } else {
            panel(dc, 417, 166, 452, 195, 0xf4f4ed);
            label(
                dc,
                443,
                197,
                404,
                32,
                18,
                true,
                teal,
                "出现点与背景点的对照模型",
            );
            label(dc,443,241,395,105,15,false,ink,"在各环境层共同有效的范围内抽取背景点，按类别平衡权重。使用分层随机五折验证，评估阈值为 0.5。图中分值表示相对适生性，不能直接解释为实际出现概率。");
            label(dc,417,383,449,91,15,false,gray,"模型训练后将在这里显示预览图和折外评估指标。完整栅格、逐点验证表和模型参数将保存到分布点表旁的新目录。");
        }
        label(
            dc,
            28,
            518,
            853,
            75,
            15,
            false,
            ink,
            if s.status.is_empty() {
                "请选择出现点和环境层。原始文件保持只读。"
            } else {
                &s.status
            },
        );
        EndPaint(hwnd, &ps);
    }

    unsafe fn apply(hwnd: HWND, id: usize) {
        if APP.with(|a| a.borrow().task.is_some()) {
            return;
        }
        if id == 1 || id == 2 {
            let mut files = choose(hwnd, id == 2);
            if files.is_empty() {
                return;
            }
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.result = None;
                s.status.clear();
                if id == 1 {
                    s.csv = files.pop()
                } else {
                    s.rasters = files
                }
            });
        } else if id == 3 {
            APP.with(|a| {
                let mut s = a.borrow_mut();
                let Some(csv) = s.csv.clone() else {
                    s.status = "请先选择出现点表。".into();
                    return;
                };
                if s.rasters.is_empty() {
                    s.status = "请先选择环境层。".into();
                    return;
                }
                let layers = s.rasters.clone();
                let time = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let output = csv.with_file_name(format!("Sdmflow-{time}"));
                s.output = Some(output.clone());
                s.result = None;
                s.status = "正在检查栅格、抽样、交叉验证并生成适生性地图…".into();
                s.task = Some(std::thread::spawn(move || {
                    sdmflow_desktop::run(&csv, &layers, &output).map_err(|e| e.to_string())
                }));
            });
        }
        update(hwnd);
    }
    unsafe fn update(hwnd: HWND) {
        let active = APP.with(|a| a.borrow().task.is_some());
        for i in 1..=3 {
            EnableWindow(GetDlgItem(hwnd, i), (!active) as i32);
        }
        InvalidateRect(hwnd, null(), 0);
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_PAINT => APP.with(|a| paint(hwnd, &a.borrow())),
            WM_COMMAND if w >> 16 == 0 => apply(hwnd, w & 65535),
            WM_TIMER => {
                let changed = APP.with(|a| {
                    let mut s = a.borrow_mut();
                    if !s.task.as_ref().is_some_and(|task| task.is_finished()) {
                        return false;
                    }
                    if let Some(job) = s.task.take() {
                        match job.join() {
                            Ok(Ok(r)) => {
                                s.result = Some(r);
                                s.status = format!(
                                    "结果已保存至  {}",
                                    s.output
                                        .as_deref()
                                        .unwrap_or(std::path::Path::new(""))
                                        .display()
                                );
                            }
                            Ok(Err(e)) => s.status = format!("未完成   /   {e}"),
                            Err(_) => s.status = "计算异常中止，未发布结果。".into(),
                        }
                    }
                    true
                });
                if changed {
                    update(hwnd)
                }
            }
            WM_CLOSE if APP.with(|a| a.borrow().task.is_some()) => {
                MessageBoxW(
                    hwnd,
                    wide("正在生成结果，请等待任务结束后关闭。").as_ptr(),
                    wide("Sdmflow").as_ptr(),
                    MB_OK,
                );
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        0
    }
    pub unsafe fn start() {
        window(false);
    }

    #[test]
    fn window_can_be_created_without_showing_it() {
        unsafe {
            window(true);
        }
    }

    unsafe fn window(test: bool) {
        let module = GetModuleHandleW(null());
        let class = wide("SdmflowDesktop");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            std::process::exit(1)
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Sdmflow   |   物种分布建模").as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            935,
            635,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            std::process::exit(1)
        }
        let font = CreateFontW(
            -16,
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        for (id, y, name) in [
            (1, 204, "选择出现点 CSV"),
            (2, 342, "选择环境层 GeoTIFF"),
            (3, 435, "开始建模并导出"),
        ] {
            let h = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide(name).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                44,
                y,
                310,
                38,
                hwnd,
                id as HMENU,
                module,
                null(),
            );
            SendMessageW(h, WM_SETFONT, font as usize, 1);
        }
        if SetTimer(hwnd, 1, 250, None) == 0 {
            std::process::exit(1)
        }
        if test {
            for i in 1..=3 {
                assert!(!GetDlgItem(hwnd, i).is_null());
            }
            SendMessageW(hwnd, WM_COMMAND, 3, 0);
            APP.with(|app| assert!(!app.borrow().status.is_empty()));
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            DestroyWindow(hwnd);
            DeleteObject(font);
            return;
        }
        ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        DeleteObject(font);
    }
}
