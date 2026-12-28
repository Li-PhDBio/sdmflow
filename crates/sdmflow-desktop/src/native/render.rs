//! 原生工作台绘制。使用系统字体、离屏缓冲和局部生成的等高线，不加载外部资源。
use super::{desk, layout::*, *};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};
const INK: u32 = 0x2d2418;
const MUTED: u32 = 0x706458;
const STROKE: u32 = 0xe6e2dc;
const RAIL: u32 = 0xf3f0ed;
const PAPER: u32 = 0xffffff;
const BG: u32 = 0xfaf8f7;
const ACCENT: u32 = 0x667806;
const STRONG: u32 = 0x535b08;
const SELECT: u32 = 0xe4e7d4;

// 仅更改当前工作台，地图像元、导出配色和系统主题不受影响。
thread_local! {static DARK:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(super) fn toggle() -> bool {
    DARK.with(|v| {
        v.set(!v.get());
        v.get()
    })
}
pub(super) fn scroll_colors(outer: bool) -> (u32, u32) {
    (color_for(if outer { BG } else { PAPER }), color_for(INK))
}
pub(super) fn map_colors() -> (u32, u32, u32) {
    (color_for(INK), color_for(MUTED), color_for(PAPER))
}
fn color_for(c: u32) -> u32 {
    if !DARK.with(|v| v.get()) {
        return c;
    }
    match c {
        PAPER => 0x2d2822,
        BG => 0x221e19,
        RAIL => 0x29241f,
        INK => 0xf4f3f0,
        MUTED => 0xc1b8ad,
        STRONG => 0xc5d682,
        ACCENT => 0xbece62,
        SELECT => 0x444919,
        STROKE => 0x514a43,
        0xf6f4f1 => 0x38332f,
        0xeef8ec => 0x383c20,
        0x998d83 | 0x91867b => 0xaba39a,
        0xdbd4ca => 0x6b6259,
        0x2924b1 | 0x2c35ad | 0x2d34b8 => 0x9aa1ff,
        0xa2c792 | 0xacc8a1 => 0x606537,
        _ => c,
    }
}
pub(super) unsafe fn field_colors(dc: HDC) -> LRESULT {
    SetBkColor(dc, color_for(PAPER));
    SetTextColor(dc, color_for(INK));
    SetDCBrushColor(dc, color_for(PAPER));
    GetStockObject(DC_BRUSH) as LRESULT
}
pub(super) unsafe fn font(size: i32, bold: bool) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        if bold { 660 } else { 400 },
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Microsoft YaHei UI").as_ptr(),
    )
}
fn bounds(r: Rect) -> RECT {
    RECT {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}
unsafe fn fill(dc: HDC, r: Rect, color: u32) {
    panel(dc, r.x, r.y, r.w, r.h, color_for(color));
}
pub(super) unsafe fn card(dc: HDC, r: Rect) {
    round(dc, r, 11, PAPER, STROKE)
}
unsafe fn round(dc: HDC, r: Rect, radius: i32, color: u32, border: u32) {
    let pen = CreatePen(PS_SOLID, 1, color_for(border));
    let brush = CreateSolidBrush(color_for(color));
    let last = SelectObject(dc, pen);
    let prev = SelectObject(dc, brush);
    RoundRect(dc, r.x, r.y, r.right(), r.bottom(), radius * 2, radius * 2);
    SelectObject(dc, prev);
    SelectObject(dc, last);
    DeleteObject(pen);
    DeleteObject(brush);
}
unsafe fn lines(dc: HDC, pts: &[(i32, i32)], color: u32, weight: i32) {
    let pen = CreatePen(PS_SOLID, weight.max(1), color_for(color));
    let old = SelectObject(dc, pen);
    let path = pts.iter().map(|&(x, y)| POINT { x, y }).collect::<Vec<_>>();
    Polyline(dc, path.as_ptr(), path.len() as i32);
    SelectObject(dc, old);
    DeleteObject(pen);
}
pub(super) unsafe fn tx(dc: HDC, r: Rect, t: &str, size: i32, bold: bool, color: u32, align: u32) {
    if r.w < 3 || t.is_empty() {
        return;
    }
    let f = font(size, bold);
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color_for(color));
    let flags = if align & DT_WORDBREAK != 0 {
        0
    } else {
        DT_SINGLELINE | DT_VCENTER
    };
    DrawTextW(
        dc,
        wide(t).as_ptr(),
        -1,
        &mut bounds(r),
        align | flags | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    DeleteObject(f);
}
unsafe fn icon(dc: HDC, x: i32, y: i32, id: i32, color: u32) {
    let p = |pairs: &[(i32, i32)]| {
        lines(
            dc,
            &pairs.iter().map(|q| (q.0 + x, q.1 + y)).collect::<Vec<_>>(),
            color,
            1,
        )
    };
    match id {
        150 => {
            p(&[(1, 15), (1, 3), (7, 3), (9, 5), (17, 5), (17, 15), (1, 15)]);
            p(&[(1, 8), (17, 8)]);
        }
        151 => {
            p(&[(6, 3), (3, 3), (3, 17), (15, 17), (15, 3), (12, 3)]);
            p(&[(6, 4), (6, 1), (12, 1), (12, 4), (6, 4)]);
            p(&[(5, 10), (8, 13), (13, 7)]);
        }
        152 => {
            p(&[(3, 5), (9, 13), (15, 5), (3, 5)]);
            for (i, j) in [(3, 5), (9, 13), (15, 5)] {
                round(dc, rect(x + i - 2, y + j - 2, 5, 5), 2, PAPER, color);
            }
        }
        153 => {
            p(&[
                (1, 4),
                (6, 1),
                (12, 4),
                (17, 1),
                (17, 14),
                (12, 17),
                (6, 14),
                (1, 17),
                (1, 4),
            ]);
            p(&[(6, 1), (6, 14)]);
            p(&[(12, 4), (12, 17)]);
        }
        154 => {
            p(&[(2, 2), (2, 16), (17, 16)]);
            for (i, h) in [(6, 9), (10, 3), (14, 7)] {
                p(&[(i, h), (i, 13)]);
            }
        }
        169 => {
            round(dc, rect(x + 1, y + 1, 16, 16), 8, color, color);
            round(dc, rect(x + 6, y - 1, 13, 13), 7, RAIL, RAIL);
        }
        168 => {
            p(&[(2, 9), (16, 9)]);
            p(&[(9, 2), (9, 16)]);
        }
        155 => {
            p(&[(1, 3), (17, 3), (17, 15), (1, 15), (1, 3)]);
            p(&[(11, 3), (11, 15)]);
        }
        _ => {
            round(dc, rect(x + 1, y + 1, 16, 16), 8, RAIL, color);
            tx(dc, rect(x, y - 1, 18, 18), "?", 13, true, color, DT_CENTER);
        }
    }
}
unsafe fn hero(dc: HDC, r: Rect) {
    let id = SaveDC(dc);
    // GDI 裁剪区使用设备像素，图形和文字使用逻辑像素。
    let mut points = [
        POINT { x: r.x, y: r.y },
        POINT {
            x: r.right(),
            y: r.bottom(),
        },
        POINT { x: 30, y: 30 },
    ];
    LPtoDP(dc, points.as_mut_ptr(), points.len() as i32);
    let clip = CreateRoundRectRgn(
        points[0].x,
        points[0].y,
        points[1].x + 1,
        points[1].y + 1,
        points[2].x,
        points[2].y,
    );
    ExtSelectClipRgn(dc, clip, RGN_AND);
    DeleteObject(clip);
    let split = r.w * 36 / 100;
    for i in 0..r.w {
        let k = i as f64 / r.w as f64;
        let tone = |a: f64, b: f64| (a + (b - a) * k).round() as u32;
        fill(
            dc,
            rect(r.x + i, r.y, 1, r.h),
            if DARK.with(|v| v.get()) {
                tone(34., 22.) | tone(58., 76.) << 8 | tone(53., 66.) << 16
            } else {
                tone(241., 196.) | tone(250., 231.) << 8 | tone(246., 219.) << 16
            },
        );
    }
    let (cx, cy) = (r.x + r.w * 74 / 100, r.y + 90);
    for i in 1..=25 {
        let mut ring = Vec::new();
        for j in 0..=180 {
            let t = j as f64 * std::f64::consts::TAU / 180.;
            let a = 1. + 0.08 * (t * 3. + i as f64 * 0.05).sin() + 0.045 * (t * 5.).cos();
            let rad = i as f64 * 13. * a;
            let x = cx + (rad * (t.cos() * 1.17 - 0.25 * t.sin())) as i32;
            let y = cy + (rad * t.sin()) as i32;
            if x >= r.x + split && y >= r.y - 10 && y <= r.bottom() + 10 {
                ring.push((x, y))
            } else if !ring.is_empty() {
                if ring.len() > 1 {
                    lines(dc, &ring, 0xa2c792, 1);
                }
                ring.clear();
            }
        }
        if ring.len() > 1 {
            lines(dc, &ring, 0xacc8a1, 1);
        }
    }
    let x = r.x + r.w * 84 / 100;
    let y = r.y + r.h / 2;
    round(dc, rect(x - 25, y - 25, 51, 51), 26, PAPER, 0xc4ded2);
    let mut pin = (0..=32)
        .map(|i| {
            let t = 2.6 + i as f64 * 4.22 / 32.;
            (
                x + (t.cos() * 8.).round() as i32,
                y - 2 + (t.sin() * 8.).round() as i32,
            )
        })
        .collect::<Vec<_>>();
    pin.push((x, y + 10));
    pin.push(pin[0]);
    lines(dc, &pin, ACCENT, 2);
    round(dc, rect(x - 2, y - 5, 5, 5), 2, ACCENT, ACCENT);
    RestoreDC(dc, id);
}
unsafe fn preview(dc: HDC, r: Rect, s: &Summary) {
    if s.width == 0 || s.height == 0 || s.width.checked_mul(s.height) != Some(s.preview.len()) {
        return;
    }
    let mut bmp = BITMAPINFO::default();
    bmp.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmp.bmiHeader.biWidth = s.width as i32;
    bmp.bmiHeader.biHeight = -(s.height as i32);
    bmp.bmiHeader.biPlanes = 1;
    bmp.bmiHeader.biBitCount = 32;
    let k = (r.w as f64 / s.width as f64).min(r.h as f64 / s.height as f64);
    let w = ((s.width as f64 * k) as i32).max(1);
    let h = ((s.height as f64 * k) as i32).max(1);
    StretchDIBits(
        dc,
        r.x + (r.w - w) / 2,
        r.y + (r.h - h) / 2,
        w,
        h,
        0,
        0,
        s.width as i32,
        s.height as i32,
        s.preview.as_ptr().cast(),
        &bmp,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
unsafe fn inspector(dc: HDC, s: &Screen) {
    let u = &s.ui;
    let p = &u.plan;
    let d = &u.facts;
    let x = p.width - p.side;
    let left = x + 20;
    let w = p.side - 40;
    fill(dc, rect(x, p.top, p.side, p.bottom - p.top), PAPER);
    fill(dc, rect(x, p.top, 1, p.bottom - p.top), STROKE);
    tx(
        dc,
        rect(left, p.top + 17, w - 32, 24),
        if d.projection.batch_context {
            "批量投影检查器"
        } else if u.page == Page::Example {
            "当前工程 · 示例未载入"
        } else {
            "工程检查器"
        },
        17,
        true,
        INK,
        0,
    );
    let mut y = p.top + if p.bottom - p.top < 235 { 45 } else { 54 };
    let batch = &d.projection;
    let rows = if batch.batch_context {
        [
            ("归档响应", batch.archive_response.clone()),
            ("可用成员", batch.available.to_string()),
            (
                "本批选择",
                if batch.member_count == 0 {
                    "自动".into()
                } else {
                    format!("{} 个", batch.member_count)
                },
            ),
            (
                "输入来源",
                if batch.using_stacks {
                    "预测栈".into()
                } else {
                    "环境变量".into()
                },
            ),
            ("输入时段", batch.input_count.to_string()),
            (
                "附加图层",
                format!("二值 {} · 过滤 {}", batch.binary_count, batch.filter_count),
            ),
            (
                "变化配对",
                if batch.pair_count == 0 {
                    "自动".into()
                } else {
                    format!("{} 组", batch.pair_count)
                },
            ),
        ]
    } else {
        [
            ("响应类型", d.response.clone()),
            ("样本数", d.rows.clone()),
            ("环境变量", d.nvars.to_string()),
            ("参数来源", d.source.clone()),
            ("基础模型", d.models.clone()),
            ("并行上限", d.workers.clone()),
            ("情景数", d.nscenarios.to_string()),
        ]
    };
    let step = ((p.bottom - y - 9) / 7).clamp(16, 32);
    for (name, value) in rows {
        tx(dc, rect(left, y, 80, step), name, 14, false, MUTED, 0);
        tx(
            dc,
            rect(left + 78, y, w - 78, step),
            &value,
            14,
            true,
            INK,
            DT_RIGHT,
        );
        y += step;
    }
    if y + 155 > p.bottom {
        return;
    }
    y += 16;
    fill(dc, rect(left, y, w, 1), STROKE);
    y += 19;
    tx(dc, rect(left, y, w, 24), "准备进度", 15, true, INK, 0);
    y += 32;
    let tasks = if batch.batch_context {
        [
            ("来源目录", !batch.root.is_empty()),
            ("成员匹配", batch.members_valid),
            ("投影输入", batch.input_count > 0),
            ("批量结果", batch.batch_result && d.ready),
        ]
    } else {
        [
            ("观测记录", !d.csv.is_empty()),
            ("环境变量", d.nvars > 0),
            ("算法选择", !d.models.is_empty()),
            ("计算结果", d.ready),
        ]
    };
    for (title, done) in tasks {
        if y + 25 >= p.bottom {
            break;
        }
        let c = if done { ACCENT } else { MUTED };
        round(
            dc,
            rect(left, y + 6, 15, 15),
            8,
            if done { ACCENT } else { PAPER },
            c,
        );
        if done {
            lines(
                dc,
                &[(left + 4, y + 13), (left + 7, y + 16), (left + 11, y + 10)],
                PAPER,
                2,
            );
        }
        tx(
            dc,
            rect(left + 26, y, w - 26, 26),
            &format!("{} · {title}", if done { "已就绪" } else { "待完成" }),
            14,
            false,
            c,
            0,
        );
        y += 31;
    }
    if y + 117 < p.bottom {
        round(dc, rect(left, y + 16, w, 92), 12, 0xf6f4f1, 0xf6f4f1);
        tx(
            dc,
            rect(left + 13, y + 25, w - 24, 23),
            "本地工作区",
            14,
            true,
            INK,
            0,
        );
        tx(
            dc,
            rect(left + 13, y + 51, w - 25, 52),
            "文件在本机读取。任务完成后，可从结果页查看地图和报告。",
            13,
            false,
            MUTED,
            DT_WORDBREAK,
        );
    }
}
fn status(s: &Screen) -> String {
    if !s.status.is_empty() {
        s.status.clone()
    } else if s.ui.facts.csv.is_empty() {
        "等待导入记录表".into()
    } else {
        "已载入记录表，请核对设置".into()
    }
}
unsafe fn scene(dc: HDC, s: &Screen) {
    let u = &s.ui;
    let p = &u.plan;
    let (w, h, b, l) = (p.width, p.height, p.bottom, p.rail);
    fill(dc, rect(0, 0, w + 2, h + 2), BG);
    if l > 0 {
        fill(dc, rect(0, 0, l, h + 2), RAIL);
        fill(dc, rect(l - 1, 0, 1, h + 2), STROKE);
        tx(dc, rect(65, 15, l - 68, 37), "Sdmflow", 21, true, INK, 0);
        round(dc, rect(22, 17, 34, 34), 10, ACCENT, ACCENT);
        for i in 0..3 {
            let path = (0..21)
                .map(|a| {
                    let x = a as f64 / 20.;
                    (
                        27 + a,
                        27 + 5 * i + (10. * (x - 0.68).powi(2) * 2.).round() as i32,
                    )
                })
                .collect::<Vec<_>>();
            lines(dc, &path, PAPER, 1);
        }
        round(dc, rect(41, 39, 5, 5), 3, 0x9adef4, 0x9adef4);
        tx(dc, rect(24, 73, l - 32, 23), "当前工程", 13, true, MUTED, 0);
        if b > 357 {
            tx(
                dc,
                rect(24, b + 9, l - 30, 30),
                concat!("Sdmflow  ", env!("CARGO_PKG_VERSION")),
                13,
                false,
                MUTED,
                0,
            );
        }
    }
    fill(dc, rect(l, 0, w - l + 1, p.top), PAPER);
    fill(dc, rect(l, p.top - 1, w - l + 1, 1), STROKE);
    let tw = p.slot(4).map_or(110, |c| c.r.x - l - 32);
    let d = &u.facts;
    let compact_example = tw < 188 && u.project.starts_with("欧洲冷杉 · ");
    let sample = if compact_example && d.rows.parse::<usize>().is_ok() {
        format!("{} 条记录", d.rows)
    } else {
        d.sample.clone()
    };
    let title = if compact_example {
        "欧洲冷杉"
    } else if !u.project.is_empty() {
        &u.project
    } else if !d.species.is_empty() {
        &d.species
    } else if !d.csv.is_empty() {
        &d.csv
    } else {
        "未命名工程"
    };
    tx(dc, rect(l + 17, 10, tw, 24), title, 16, true, INK, 0);
    tx(
        dc,
        rect(l + 17, 35, tw, 20),
        if d.busy {
            "任务运行中"
        } else if d.projection.batch_context {
            d.projection.subtitle(d.ready)
        } else if d.ready {
            "已生成结果"
        } else if d.csv.is_empty() {
            "尚未载入数据"
        } else {
            &sample
        },
        13,
        false,
        MUTED,
        0,
    );
    if !p.drawer {
        let saved = SaveDC(dc);
        IntersectClipRect(dc, l, p.top, w - p.side, b);
        for Element(r, style, title) in &p.elements {
            let r = r.moved(-u.scroll);
            if r.y >= b || r.bottom() <= p.top {
                continue;
            }
            match style {
                Ink::Title => tx(dc, r, title, 27, true, INK, 0),
                Ink::Section => tx(dc, r, title, if r.h == 29 { 20 } else { 17 }, true, INK, 0),
                Ink::Label => tx(dc, r, title, 14, true, INK, 0),
                Ink::Accent => tx(dc, r, title, 13, true, STRONG, 0),
                Ink::Path => tx(
                    dc,
                    r,
                    if title.is_empty() {
                        "可选，尚未选择"
                    } else {
                        title
                    },
                    13,
                    false,
                    MUTED,
                    0,
                ),
                Ink::Note => tx(dc, r, title, 14, false, MUTED, DT_WORDBREAK),
                Ink::Warning => tx(dc, r, title, 14, true, 0x2c35ad, DT_WORDBREAK),
                Ink::Rule => fill(dc, r, STROKE),
                Ink::Card => round(dc, r, 13, PAPER, STROKE),
                Ink::Hero => hero(dc, r),
                Ink::Map => {
                    if let Some(summary) = &s.result {
                        preview(dc, r, summary);
                    }
                }
            }
        }
        for c in &p.controls {
            if c.fixed || !controls::is_edit(c.id) {
                continue;
            }
            let r = c.r.moved(-u.scroll);
            if r.bottom() > p.top && r.y < p.bottom {
                round(
                    dc,
                    rect(r.x - 2, r.y - 2, r.w + 4, r.h + 4),
                    7,
                    PAPER,
                    0xdbd4ca,
                );
            }
        }
        RestoreDC(dc, saved);
    }
    if p.side > 0 {
        inspector(dc, s);
    }
    fill(dc, rect(l, b, w - l + 1, h - b + 1), PAPER);
    fill(dc, rect(l, b, w - l + 1, 1), STROKE);
    if p.slot(157).is_none_or(|c| !c.fixed) {
        tx(
            dc,
            rect(l + 20, b + 6, w - l - 45, 36),
            &status(s),
            14,
            false,
            if u.error { 0x2c35ad } else { MUTED },
            0,
        );
    }
}
unsafe fn mapmode(dc: HDC, dpi: i32) {
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 96, 96, null_mut());
    SetViewportExtEx(dc, dpi, dpi, null_mut());
}
pub(super) unsafe fn paint(hwnd: HWND, target: HDC) {
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    if r.right <= 0 || r.bottom <= 0 {
        return;
    }
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, r.right, r.bottom);
    if dc.is_null() || bmp.is_null() {
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        return;
    }
    let prev = SelectObject(dc, bmp);
    let saved = SaveDC(dc);
    SetBkMode(dc, TRANSPARENT as i32);
    APP.with(|a| {
        let Ok(s) = a.try_borrow() else {
            return;
        };
        if let Some(browser) = &s.atlas {
            fill(dc, rect(0, 0, r.right, r.bottom), BG);
            mapmode(dc, s.ui.dpi.max(96));
            browser.paint(dc);
        } else if s.ui.active {
            mapmode(dc, s.ui.dpi.max(96));
            scene(dc, &s);
        } else {
            fill(dc, rect(0, 0, r.right, r.bottom), BG);
        }
    });
    RestoreDC(dc, saved);
    BitBlt(target, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, prev);
    DeleteObject(bmp);
    DeleteDC(dc);
}

pub(super) unsafe fn button(hwnd: HWND, param: LPARAM) -> LRESULT {
    let b = &*(param as *const DRAWITEMSTRUCT);
    let id = b.CtlID as i32;
    let dc = b.hDC;
    let disabled = b.itemState & ODS_DISABLED != 0;
    let pressed = b.itemState & ODS_SELECTED != 0;
    let focus = b.itemState & ODS_FOCUS != 0;
    APP.with(|a| {
        let Ok(s) = a.try_borrow() else {
            return;
        };
        let u = &s.ui;
        if !u.active {
            return;
        }
        let save = SaveDC(dc);
        let dpi = u.dpi.max(1);
        mapmode(dc, dpi);
        let w = (b.rcItem.right * 96 + dpi / 2) / dpi;
        let h = (b.rcItem.bottom * 96 + dpi / 2) / dpi;
        let r = rect(0, 0, w, h);
        let nav = (150..=154).contains(&id);
        let rail = (nav || matches!(id, 158 | 168 | 169))
            && u.plan.rail > 0
            && u.plan.slot(id).is_some_and(|c| c.fixed);
        let fixed = u.plan.slot(id).is_some_and(|c| c.fixed);
        let selected = nav && u.page.tab() == (id - 150) as usize
            || id == 159 && !u.facts.table
            || id == 160 && u.facts.table;
        let primary = matches!(id, 3 | 156 | 133 | 178 | 172 | 193 | 238 | 247);
        let accent = matches!(
            id,
            1 | 2 | 8 | 51 | 102 | 162 | 164 | 157 | 171 | 182 | 184..=187 | 197 | 236 | 243
        );
        let bg = if rail {
            RAIL
        } else if (fixed && s.atlas.is_none())
            || matches!(id, 2 | 6 | 7 | 8 | 9 | 51 | 52 | 137 | 138 | 159 | 160)
        {
            PAPER
        } else if matches!(id, 1 | 162 | 171) && (id != 171 || u.facts.csv.is_empty()) {
            0xeef8ec
        } else {
            BG
        };
        fill(dc, rect(0, 0, w + 1, h + 1), bg);
        let color = if disabled {
            0x998d83
        } else if primary {
            PAPER
        } else if selected || accent {
            STRONG
        } else if id == 10 {
            0x2924b1
        } else {
            INK
        };
        let inside = if disabled {
            0xf6f4f1
        } else if pressed && primary {
            STRONG
        } else if primary {
            ACCENT
        } else if pressed || selected {
            SELECT
        } else if nav || matches!(id, 158 | 166 | 168 | 169) {
            bg
        } else {
            PAPER
        };
        let border = if focus {
            ACCENT
        } else if primary || nav || matches!(id, 166 | 158 | 168 | 169) {
            inside
        } else {
            STROKE
        };
        let mut caption = desk::text(hwnd, id);
        if id == 157 && fixed {
            let alert = u.error || s.status.starts_with("未完成");
            let c = if alert {
                0x2d34b8
            } else if u.facts.busy || u.facts.ready {
                ACCENT
            } else {
                0xa79d90
            };
            round(dc, rect(3, h / 2 - 4, 8, 8), 4, c, c);
            tx(
                dc,
                rect(19, 0, w - 126, h),
                &status(&s).replace(['\n', '\r'], " "),
                14,
                false,
                if alert { c } else { MUTED },
                0,
            );
            tx(
                dc,
                rect(w - 99, 0, 95, h),
                "任务详情  ›",
                14,
                true,
                STRONG,
                DT_RIGHT,
            );
        } else {
            round(dc, r, if rail { 11 } else { 8 }, inside, border);
            if rail {
                icon(dc, 13, h / 2 - 9, id, if selected { STRONG } else { MUTED });
                tx(dc, rect(43, 0, w - 46, h), &caption, 15, selected, color, 0);
            } else if id == 155 {
                icon(dc, (w - 18) / 2, h / 2 - 9, 155, STRONG);
            } else {
                if id == 166 {
                    caption = "×".into();
                }
                if id == 3 && w < 132 {
                    caption = "开始建模".into();
                }
                if matches!(id, 4 | 5) && w < 80 {
                    caption = if id == 4 { "打开" } else { "另存" }.into();
                }
                tx(
                    dc,
                    r,
                    &caption,
                    if id == 166 {
                        22
                    } else if w < 93 {
                        13
                    } else {
                        14
                    },
                    primary || selected || id == 1,
                    color,
                    DT_CENTER,
                );
            }
        }
        if focus {
            DrawFocusRect(dc, &bounds(rect(3, 3, w - 6, h - 6)));
        }
        RestoreDC(dc, save);
    });
    1
}

// 保留系统的选择、键盘和辅助技术接口，只接管折叠状态和复选框外观。
pub(super) unsafe fn skin(hwnd: HWND) {
    for id in 1..=projection::LAST {
        if desk::combo(id)
            || projection::metric_control(id)
            || matches!(id, 24 | 30..=43 | 47 | 58 | 75 | 122 | 125 | 128 | 141)
        {
            windows_sys::Win32::UI::Shell::SetWindowSubclass(
                GetDlgItem(hwnd, id),
                Some(field_proc),
                1,
                id as usize,
            );
        }
    }
}
unsafe extern "system" fn field_proc(
    c: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    token: usize,
) -> LRESULT {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled},
        Shell::{DefSubclassProc, RemoveWindowSubclass},
    };
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(c, Some(field_proc), 1);
    }
    if msg != WM_PAINT && msg != WM_PRINTCLIENT {
        let v = DefSubclassProc(c, msg, w, l);
        if matches!(
            msg,
            WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_ENABLE
                | BM_SETCHECK
                | CB_SETCURSEL
                | WM_LBUTTONUP
                | WM_KEYUP
        ) {
            InvalidateRect(c, null(), 0);
        }
        return v;
    }
    let mut ps = PAINTSTRUCT::default();
    let dc = if msg == WM_PAINT {
        BeginPaint(c, &mut ps)
    } else {
        w as HDC
    };
    if dc.is_null() {
        return 0;
    }
    let save = SaveDC(dc);
    let mut area = RECT::default();
    GetClientRect(c, &mut area);
    let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(c).max(96) as i32;
    mapmode(dc, dpi);
    let width = area.right * 96 / dpi;
    let h = area.bottom * 96 / dpi;
    let id = token as i32;
    let mut name = desk::text(GetParent(c), id);
    if id == 142 && width < 248 {
        match SendMessageW(c, CB_GETCURSEL, 0, 0) {
            1 => name = "cito · SGD 0.01".into(),
            2 => name = "cito · SGD 0.001".into(),
            0 => name = "跟随参数来源".into(),
            _ => {}
        }
    }
    let enabled = IsWindowEnabled(c) != 0;
    let focused = GetFocus() == c;
    let edge = if focused { ACCENT } else { 0xdbd4ca };
    let ink = if enabled { INK } else { 0x91867b };
    fill(dc, rect(0, 0, width + 2, h + 2), PAPER);
    if desk::combo(id) {
        round(
            dc,
            rect(0, 0, width, h),
            7,
            if enabled { PAPER } else { BG },
            edge,
        );
        tx(dc, rect(9, 0, width - 32, h), &name, 14, false, ink, 0);
        lines(
            dc,
            &[
                (width - 20, h / 2 - 2),
                (width - 15, h / 2 + 3),
                (width - 10, h / 2 - 2),
            ],
            MUTED,
            2,
        );
    } else {
        let checked = SendMessageW(c, BM_GETCHECK, 0, 0) == 1;
        let bg = if !enabled {
            STROKE
        } else if checked {
            ACCENT
        } else {
            PAPER
        };
        round(
            dc,
            rect(2, h / 2 - 8, 17, 17),
            5,
            bg,
            if checked { bg } else { edge },
        );
        if checked {
            lines(dc, &[(6, h / 2), (9, h / 2 + 3), (15, h / 2 - 4)], PAPER, 2);
        }
        tx(
            dc,
            rect(26, 0, width - 26, h),
            &name,
            14,
            checked,
            if checked && enabled { STRONG } else { ink },
            0,
        );
    }
    if focused {
        DrawFocusRect(dc, &bounds(rect(1, 1, width - 2, h - 2)));
    }
    RestoreDC(dc, save);
    if msg == WM_PAINT {
        EndPaint(c, &ps);
    }
    0
}
