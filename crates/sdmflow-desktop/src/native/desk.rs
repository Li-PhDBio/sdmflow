//! 桌面工作台。窗口操作和绘制只读取已记录的状态，拟合仍走原有工作线程。
use super::{layout::*, *};
use windows_sys::Win32::UI::{
    Controls::{SetScrollInfo, EM_SETLIMITTEXT},
    HiDpi::GetDpiForWindow,
    Input::KeyboardAndMouse::{GetFocus, GetKeyState, IsWindowEnabled, SetFocus},
    Shell::{DragFinish, DragQueryFileW, HDROP},
};
#[derive(Default)]
pub(super) struct Facts {
    pub csv: String,
    pub sample: String,
    pub layers: String,
    pub evaluation: String,
    pub mask: String,
    pub scenarios: String,
    pub template: String,
    pub ready: bool,
    pub busy: bool,
    pub has_map: bool,
    pub output: String,
    pub summary: String,
    pub metrics: Vec<String>,
    pub batch: bool,
    pub rule_count: usize,
    pub rule_hint: String,
    pub reference_rule: bool,
    pub ensemble_index: bool,
    pub projection_index: bool,
    pub projection: projection::Display,
    pub selected_group: bool,
    pub maxnet_warning: bool,
    pub frequency_preview: bool,
    pub class_preview: bool,
    pub filled: usize,
    pub table: bool,
    pub cito: bool,
    pub lower: bool,
    pub species: String,
    pub rows: String,
    pub nvars: usize,
    pub nscenarios: usize,
    pub models: String,
    pub response: String,
    pub source: String,
    pub workers: String,
}
#[derive(Default)]
pub(super) struct Ui {
    pub page: Page,
    pub back: Page,
    pub inspector: Option<bool>,
    pub plan: Plan,
    pub facts: Facts,
    pub scroll: i32,
    pub dpi: i32,
    pub active: bool,
    pub error: bool,
    pub project: String,
    pub font: HFONT,
    preview: Option<Preview>,
    pending: Option<std::sync::mpsc::Receiver<Preview>>,
    scanned: PathBuf,
    rem: i32,
}
#[derive(Default)]
struct Preview {
    species: String,
    rows: usize,
    text: String,
    warning: String,
    fields: Vec<String>,
}
fn inspect(path: &Path) -> Result<Preview, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let truncated = file.metadata().map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024;
    let mut data = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(file.take(32 * 1024 * 1024));
    let mut v = Preview::default();
    let h = data.headers().map_err(|e| e.to_string())?;
    let sp = h.iter().position(|key| {
        key.eq_ignore_ascii_case("species")
            || key.eq_ignore_ascii_case("scientificname")
            || key == "物种"
    });
    v.fields = h
        .iter()
        .filter(|s| s.starts_with("var_"))
        .map(String::from)
        .collect();
    let show = |rec: &csv::StringRecord| {
        rec.iter()
            .take(36)
            .map(|s| s.chars().take(100).collect::<String>())
            .collect::<Vec<_>>()
            .join("  |  ")
    };
    v.text = show(h) + "\r\n\r\n";
    for row in data.records() {
        let Ok(r) = row else {
            v.warning = "预览未读完整，请核对 CSV 列数与编码".into();
            break;
        };
        if v.rows == 0 {
            v.species = sp
                .and_then(|i| r.get(i))
                .unwrap_or("")
                .chars()
                .take(120)
                .collect();
        }
        if v.rows < 12 {
            v.text += &show(&r);
            v.text += "\r\n";
        }
        v.rows += 1;
    }
    if truncated {
        v.warning = "大表仅预览开头 32 MiB，准确行数请运行核查".into();
    }
    if !v.warning.is_empty() {
        v.text += &format!("\r\n{}", v.warning);
    }
    Ok(v)
}
pub(super) fn scan(force: bool) {
    APP.with(|a| {
        let mut s = a.borrow_mut();
        let path = s.form.observations.clone();
        if !force && path == s.ui.scanned {
            return;
        }
        s.ui.scanned = path.clone();
        s.ui.preview = None;
        s.ui.pending = None;
        if !path.as_os_str().is_empty() {
            let (send, recv) = std::sync::mpsc::channel();
            s.ui.pending = Some(recv);
            std::thread::spawn(move || {
                let r = inspect(&path).unwrap_or_else(|warning| Preview {
                    text: warning.clone(),
                    warning,
                    ..Default::default()
                });
                let _ = send.send(r);
            });
        }
    })
}
pub(super) fn poll() -> bool {
    APP.with(|a| {
        let mut s = a.borrow_mut();
        let Some(v) = s.ui.pending.as_ref().and_then(|r| r.try_recv().ok()) else {
            return false;
        };
        s.ui.preview = Some(v);
        s.ui.pending = None;
        true
    })
}
fn file(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}
pub(super) unsafe fn text(hwnd: HWND, id: i32) -> String {
    let mut v = [0_u16; 512];
    let n = GetWindowTextW(GetDlgItem(hwnd, id), v.as_mut_ptr(), v.len() as i32);
    String::from_utf16_lossy(&v[..n.max(0) as usize])
}
pub(super) fn valid(idx: usize, name: &str) -> bool {
    idx < 2
        || if idx == 5 || idx == 6 {
            matches!(name, "CTA" | "DNN" | "FDA" | "MARS" | "RF" | "XGBOOST")
                || idx == 6 && matches!(name, "GAM" | "GLM")
        } else {
            matches!(
                name,
                "CTA" | "DNN" | "GAM" | "GBM" | "GLM" | "MARS" | "RF" | "XGBOOST"
            )
        }
}
unsafe fn collect(hwnd: HWND, s: &Screen) -> Facts {
    let p = &s.form;
    let idx = SendMessageW(GetDlgItem(hwnd, 11), CB_GETCURSEL, 0, 0) as usize;
    let kind = RESPONSE.get(idx).map_or("presence", |r| r.0);
    let checked = |id| SendMessageW(GetDlgItem(hwnd, id), BM_GETCHECK, 0, 0) == 1;
    let models = MODELS
        .iter()
        .enumerate()
        .filter(|(i, _)| checked(*i as i32 + 30))
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join("、");
    let mut d = Facts {
        csv: file(&p.observations),
        mask: p.mask.as_deref().map(file).unwrap_or_default(),
        evaluation: p.evaluation.as_deref().map(file).unwrap_or_default(),
        template: p
            .template
            .as_deref()
            .map(file)
            .unwrap_or_else(|| "自动使用输入网格".into()),
        busy: s.task.is_some(),
        projection_index: IsWindowEnabled(GetDlgItem(hwnd, 187)) != 0,
        projection: projection::inspect(s, kind),
        ready: s.result.is_some() && s.output.is_some(),
        rule_count: s.editor.rules.len(),
        rule_hint: if s.ui.page == Page::Ensemble {
            ensemble::hint(hwnd, &s.editor)
        } else {
            String::new()
        },
        reference_rule: SendMessageW(GetDlgItem(hwnd, 176), CB_GETCURSEL, 0, 0) == 1,
        ensemble_index: IsWindowEnabled(GetDlgItem(hwnd, 182)) != 0,
        table: !p.table_columns.is_empty(),
        filled: p.odmap.len(),
        nvars: p.layers.len() + p.table_columns.len(),
        nscenarios: p.scenarios.len(),
        source: if checked(141) {
            "Bigboss · 旧工程"
        } else if checked(122) {
            "参考"
        } else {
            "手动"
        }
        .into(),
        models,
        workers: text(hwnd, 143),
        response: text(hwnd, 11),
        lower: SendMessageW(GetDlgItem(hwnd, 142), CB_GETCURSEL, 0, 0) == 2,
        cito: matches!(
            SendMessageW(GetDlgItem(hwnd, 142), CB_GETCURSEL, 0, 0),
            1 | 2
        ),
        ..Default::default()
    };
    d.layers = if d.nvars == 0 {
        "选择 1 至 24 张单波段 GeoTIFF".into()
    } else {
        p.layers
            .iter()
            .map(|f| file(f))
            .chain(p.table_columns.iter().cloned())
            .collect::<Vec<_>>()
            .join("   ")
    };
    {
        d.scenarios = if p.scenarios.is_empty() {
            "可选，支持多个未来情景".into()
        } else {
            p.scenarios.keys().cloned().collect::<Vec<_>>().join("、")
        };
    }
    d.rows = if d.csv.is_empty() {
        "待导入"
    } else {
        "读取中…"
    }
    .into();
    d.sample = d.rows.clone();
    if let Some(pre) = &s.ui.preview {
        d.species = pre.species.clone();
        d.rows = if pre.warning.is_empty() {
            pre.rows.to_string()
        } else {
            "待核查".into()
        };
        d.sample = if pre.warning.is_empty() {
            format!("{}    {} 条记录", d.species, d.rows)
        } else {
            pre.warning.clone()
        };
    }
    d.output = if d.ready {
        file(s.output.as_ref().unwrap())
    } else {
        "未生成结果".into()
    };
    if let Some(r) = &s.result {
        d.has_map =
            r.width > 0 && r.height > 0 && r.width.checked_mul(r.height) == Some(r.preview.len());
        d.selected_group = s
            .output
            .as_ref()
            .is_some_and(|p| p.join("members.json").is_file());
        d.maxnet_warning = s
            .output
            .as_ref()
            .is_some_and(|p| p.join("convergence_warnings.csv").is_file());
        d.class_preview = matches!(p.response.as_str(), "ordinal" | "multiclass");
        d.frequency_preview = d.selected_group && d.class_preview && p.ensemble == "EMfreq";
        d.summary = if d.selected_group
            || d.projection.batch_result
            || (d.ensemble_index && r.presences + r.background == 0)
        {
            String::new()
        } else if r.presences + r.background == 0 {
            "投影或重组已经完成。请在结果目录中查看输出。".into()
        } else if SendMessageW(GetDlgItem(hwnd, 11), CB_GETCURSEL, 0, 0) < 2 {
            format!(
                "出现点 {}    {} {}    合计 {} 条",
                r.presences,
                if SendMessageW(GetDlgItem(hwnd, 11), CB_GETCURSEL, 0, 0) == 0 {
                    "背景点"
                } else {
                    "缺失点"
                },
                r.background,
                r.presences + r.background
            )
        } else {
            format!("合计 {} 条样本", r.presences + r.background)
        };
        if s.output
            .as_ref()
            .is_some_and(|p| p.join("runs.json").is_file())
        {
            d.batch = true;
            d.summary += "。批量任务的样本数和预览取最后一次，汇总指标为各次有效值的均值。";
        }
        d.metrics = r
            .metrics
            .iter()
            .map(|(k, v)| {
                format!(
                    "{k}  {}",
                    v.map(|x| format!("{x:.4}"))
                        .unwrap_or_else(|| "缺失".into())
                )
            })
            .collect();
    }
    d
}
pub(super) unsafe fn extra(hwnd: HWND, module: HINSTANCE) {
    for (n, label) in TABS
        .iter()
        .enumerate()
        .map(|(i, l)| (150 + i as i32, *l))
        .chain([
            (155, "工程检查器"),
            (156, "采样核查"),
            (157, "任务详情"),
            (158, "操作说明"),
            (159, "栅格图层"),
            (160, "表格列"),
            (161, "查看配置"),
            (162, "预览记录"),
            (164, "分组统计"),
            (165, "返回"),
            (166, "关闭检查器"),
            (167, "载入评分"),
            (168, "新建工程"),
            (169, "深色外观"),
            (171, "打开示例"),
            (172, "选择目录并打开"),
            (173, "使用本地 WorldClim"),
        ])
    {
        CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide(label).as_ptr(),
            WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
            0,
            0,
            1,
            1,
            hwnd,
            n as HMENU,
            module,
            null(),
        );
    }
    let display = CreateWindowExW(
        0,
        wide("EDIT").as_ptr(),
        null(),
        WS_CHILD | WS_TABSTOP | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
        0,
        0,
        1,
        1,
        hwnd,
        163 as HMENU,
        module,
        null(),
    );
    SendMessageW(display, EM_SETLIMITTEXT, 4 * 1024 * 1024, 0);
    let tab: i32 = 78;
    SendMessageW(
        display,
        windows_sys::Win32::UI::Controls::EM_SETTABSTOPS,
        1,
        (&tab as *const i32) as isize,
    );
    CreateWindowExW(
        0,
        wide("SCROLLBAR").as_ptr(),
        null(),
        WS_CHILD | SBS_VERT as u32,
        0,
        0,
        1,
        1,
        hwnd,
        170 as HMENU,
        module,
        null(),
    );
    windows_sys::Win32::UI::Shell::DragAcceptFiles(hwnd, 1);
    APP.with(|s| s.borrow_mut().ui.active = true);
}
pub(super) fn navigate(p: Page) {
    APP.with(|a| {
        let mut s = a.borrow_mut();
        if p.detail() && !s.ui.page.detail() {
            s.ui.back = s.ui.page;
        }
        projection::navigate(&mut s, p);
        s.ui.page = p;
        s.ui.scroll = 0;
        s.ui.rem = 0;
        if s.ui.plan.drawer {
            s.ui.inspector = None;
        }
        s.advanced = matches!(
            p,
            Page::Trees
                | Page::Learning
                | Page::Ensemble
                | Page::Method
                | Page::Report
                | Page::AdvancedSampling
        );
        s.method = p == Page::Method;
        s.learning = p == Page::Learning;
        s.assembly = matches!(p, Page::Ensemble | Page::Report);
        s.sampling = p == Page::AdvancedSampling;
        s.reporting = p == Page::Report;
    })
}
pub(super) unsafe fn action(hwnd: HWND, id: usize) -> Result<(), String> {
    use Page::*;
    let (p, back) = APP.with(|a| {
        let s = a.borrow();
        (s.ui.page, projection::return_page(&s))
    });
    let page = match id {
        171 => Example,
        184 => OutputOptions,
        185 => RangePairs,
        186 => BatchProjection,
        150..=154 => Page::tab_page(id - 150),
        156 => Page::tab_page(p.tab() + 1),
        165 => back,
        54 => {
            if p.detail() {
                back
            } else {
                Trees
            }
        }
        94 => {
            if p == Ensemble {
                Trees
            } else {
                Ensemble
            }
        }
        121 => {
            if p == Method {
                Trees
            } else {
                Method
            }
        }
        127 => AdvancedSampling,
        76 => {
            if p == Learning {
                Trees
            } else {
                Learning
            }
        }
        116 => {
            if p == Report {
                Ensemble
            } else {
                Report
            }
        }
        155 | 166 => {
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.ui.inspector = Some(id != 166 && s.ui.plan.side == 0);
            });
            return Ok(());
        }
        157 => {
            let detail = APP.with(|a| {
                let s = a.borrow();
                let mut status = s.status.clone();
                if status.is_empty() {
                    status = "尚未运行。请选择数据并核对建模设置。".into();
                }
                if s.ui.project.starts_with("欧洲冷杉 · ") {
                    if let Some(dir) = s.form.observations.parent() {
                        status += &format!("\n\n示例输入目录\n{}", dir.display());
                    }
                }
                if let Some(out) = s.output.as_ref().filter(|_| s.result.is_some()) {
                    status += &format!("\n\n结果目录\n{}", out.display());
                }
                status
            });
            MessageBoxW(
                hwnd,
                wide(&detail).as_ptr(),
                wide("任务详情").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
            return Ok(());
        }
        159 => {
            if APP.with(|a| !a.borrow().form.table_columns.is_empty()) {
                command(hwnd, 2)?;
            }
            return Ok(());
        }
        160 => {
            let fields = APP
                .with(|a| a.borrow().ui.preview.as_ref().map(|p| p.fields.clone()))
                .unwrap_or_default();
            if fields.is_empty() {
                return Err("请先选择含 var_ 前缀预测列的记录 CSV。".into());
            }
            if APP.with(|a| a.borrow().form.table_columns != fields) {
                invalidate_results(hwnd);
                APP.with(|a| {
                    let mut s = a.borrow_mut();
                    s.form.layers.clear();
                    s.form.mask = None;
                    s.form.template = None;
                    s.form.scenarios.clear();
                    s.form.table_columns = fields;
                    projection::prune(&mut s);
                });
            }
            return Ok(());
        }
        169 => {
            let dark = render::toggle();
            SetWindowTextW(
                GetDlgItem(hwnd, 169),
                wide(if dark { "浅色外观" } else { "深色外观" }).as_ptr(),
            );
            return Ok(());
        }
        168 => {
            if MessageBoxW(
                hwnd,
                wide("开始新工程将清空当前窗口中未保存的设置。磁盘上的文件会保留。").as_ptr(),
                wide("新建工程").as_ptr(),
                MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
            ) != IDOK
            {
                return Ok(());
            }
            let blank = Project::default();
            navigate(Data);
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.result = None;
                s.output = None;
                s.form = blank.clone();
                s.status.clear();
            });
            set_form(hwnd, &blank);
            Data
        }
        167 => {
            let Some(path) = choose(hwnd, 167).pop() else {
                return Ok(());
            };
            let value = score_text(&path)?;
            SetWindowTextW(GetDlgItem(hwnd, 163), wide(&value).as_ptr());
            Scores
        }
        158 | 161 | 162 => {
            let body=match id{
                158=>"Sdmflow 使用步骤\r\n\r\n1. 工程数据　导入 UTF-8 单物种 CSV，选择环境图层或 var_ 列。\r\n2. 采样核查　选择背景、验证方法和权重，可先单独导出分折。\r\n3. 模型设置　选择基础模型、训练方式和集成规则。\r\n4. 情景投影　可添加多期环境层，或单独加载已训练的模型。\r\n5. 结果与报告　查看地图、离线报告和分组统计。\r\n\r\n开始建模时，符合条件的已有拟合将自动复用。\r\n点击底部状态查看完整错误或输出路径。\r\n键盘支持 Tab、Shift + Tab、Page Up、Page Down、Alt + 1 至 5 和 Esc。".to_owned(),
                161=>serde_json::to_string_pretty(&read_form(hwnd)?).map_err(|e|e.to_string())?.replace('\n',"\r\n"),
                _=>APP.with(|a|a.borrow().ui.preview.as_ref().map(|p|p.text.clone())).ok_or("记录表正在读取中")?
            };
            SetWindowTextW(GetDlgItem(hwnd, 163), wide(&body).as_ptr());
            match id {
                158 => Help,
                161 => Config,
                _ => Preview,
            }
        }
        _ => return Ok(()),
    };
    overlay::reset(hwnd);
    navigate(page);
    projection::refresh_page(hwnd, page);
    if page == Report {
        protocol::select(hwnd, 117);
    }
    SetFocus(hwnd);
    Ok(())
}
pub(super) unsafe fn drop_csv(hwnd: HWND, drop: HDROP) {
    let mut path = vec![0u16; 32768];
    let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
    let len = DragQueryFileW(drop, 0, path.as_mut_ptr(), path.len() as u32) as usize;
    DragFinish(drop);
    if APP.with(|a| {
        let s = a.borrow();
        s.task.is_some() || s.atlas.is_some()
    }) {
        return;
    }
    let file = PathBuf::from(OsString::from_wide(&path[..len.min(path.len())]));
    if count == 1
        && file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
    {
        match load_files(hwnd, 1, vec![file]) {
            Ok(()) => {
                navigate(Page::Data);
                APP.with(|a| a.borrow_mut().ui.error = false);
            }
            Err(e) => failure(e),
        }
    } else {
        failure("请拖入一份 CSV 观测记录表。".into());
    }
    update(hwnd);
}
pub(super) fn failure(e: String) {
    APP.with(|a| {
        let mut s = a.borrow_mut();
        s.ui.error = true;
        s.status = e;
    })
}

pub(super) fn px(n: i32, dpi: i32) -> i32 {
    ((n as i64 * dpi as i64 + 48) / 96) as i32
}
pub(super) fn scaled(r: Rect, dpi: i32) -> Rect {
    rect(
        px(r.x, dpi),
        px(r.y, dpi),
        px(r.right(), dpi) - px(r.x, dpi),
        px(r.bottom(), dpi) - px(r.y, dpi),
    )
}
pub(super) fn combo(id: i32) -> bool {
    matches!(
        id,
        11 | 12 | 14 | 15 | 17 | 53 | 55 | 57 | 89 | 90 | 93 | 95
            ..=97
                | 105
                | 113
                | 117
                | 123
                | 142
                | 143
                | 174
                | 176
                | 177
                | 179
                | 190
                | 191
                | 194
                | 237
                | 239
                | 244
    )
}
fn active() -> bool {
    APP.with(|a| a.try_borrow().is_ok_and(|s| s.ui.active))
}
pub(super) unsafe fn reflow(hwnd: HWND) {
    if !active() {
        return;
    }
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let mut bounds = RECT::default();
    GetClientRect(hwnd, &mut bounds);
    if bounds.right <= 1 || bounds.bottom <= 1 {
        return;
    }
    let (page, opt, map, d, old_dpi) = APP.with(|a| {
        let s = a.borrow();
        (
            s.ui.page,
            s.ui.inspector,
            s.atlas.is_some(),
            collect(hwnd, &s),
            s.ui.dpi,
        )
    });
    let mut plan = Plan::make(
        bounds.right * 96 / dpi,
        bounds.bottom * 96 / dpi,
        page,
        opt,
        &d,
    );
    if map {
        let geo = maps::Geometry::new(plan.width, plan.height);
        geo.apply(&mut plan);
        APP.with(|a| {
            if let Some(browser) = a.borrow_mut().atlas.as_mut() {
                browser.resize(geo)
            }
        });
    }
    let scroll = APP.with(|a| a.borrow().ui.scroll.clamp(0, plan.limit()));
    let top = px(plan.top, dpi);
    let bottom = px(plan.bottom, dpi);
    let controls = plan.controls.clone();
    let limit = plan.limit();
    let bar = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_POS | SIF_PAGE,
        nMin: 0,
        nMax: plan.total - 1,
        nPage: (plan.bottom - plan.top) as u32,
        nPos: scroll,
        nTrackPos: 0,
    };
    let font_dpi = dpi;
    let old_font = APP.with(|a| a.borrow().ui.font);
    let font = if old_dpi != font_dpi || old_font.is_null() {
        super::render::font(px(15, font_dpi), false)
    } else {
        old_font
    };
    APP.with(|a| {
        let mut s = a.borrow_mut();
        let u = &mut s.ui;
        u.plan = plan;
        u.facts = d;
        u.dpi = font_dpi;
        u.scroll = scroll;
        u.font = font;
    });
    let next = if page == Page::Data {
        "采样核查  →"
    } else {
        "模型设置  →"
    };
    if text(hwnd, 156) != next {
        SetWindowTextW(GetDlgItem(hwnd, 156), wide(next).as_ptr());
    }
    for id in 1..=projection::LAST {
        let c = GetDlgItem(hwnd, id);
        if c.is_null() {
            continue;
        }
        if font != old_font && id != 170 {
            SendMessageW(c, WM_SETFONT, font as usize, 0);
            if controls::is_edit(id) && !matches!(id, 118 | 163) {
                let m = px(8, font_dpi) as isize;
                SendMessageW(
                    c,
                    windows_sys::Win32::UI::Controls::EM_SETMARGINS,
                    3,
                    m | (m << 16),
                );
            }
            if combo(id) {
                SendMessageW(c, CB_SETITEMHEIGHT, usize::MAX, px(24, font_dpi) as isize);
                let drop_width = match id {
                    179 | 190 | 191 | 194 | 237 | 239 | 244 => 444,
                    90 | 96 | 174 | 177 => 345,
                    _ => 255,
                };
                SendMessageW(c, CB_SETDROPPEDWIDTH, px(drop_width, font_dpi) as usize, 0);
            }
        }
        let slot = controls.iter().find(|t| t.id == id);
        let r = slot.map(|t| scaled(if t.fixed { t.r } else { t.r.moved(-scroll) }, dpi));
        let visible = match (r, slot) {
            (Some(r), Some(t)) => t.fixed || r.bottom() > top && r.y < bottom,
            _ => false,
        };
        let shown = GetWindowLongW(c, GWL_STYLE) as u32 & WS_VISIBLE != 0;
        if !visible {
            if shown {
                ShowWindow(c, SW_HIDE);
            }
            continue;
        }
        let r = r.unwrap();
        let fixed = slot.unwrap().fixed;
        let h = if combo(id) {
            px(if id == 105 { 435 } else { 295 }, font_dpi)
        } else {
            r.h
        };
        SetWindowPos(
            c,
            null_mut(),
            r.x,
            r.y,
            r.w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
        );
        let clipped = !fixed && (r.y < top || r.bottom() > bottom);
        let region = if clipped {
            CreateRectRgn(0, (top - r.y).max(0), r.w, (bottom - r.y).min(r.h))
        } else {
            null_mut()
        };
        if SetWindowRgn(c, region, 0) == 0 && !region.is_null() {
            DeleteObject(region);
        }
        if !shown {
            ShowWindow(c, SW_SHOWNA);
        }
        InvalidateRect(c, null(), 1);
    }
    if !map && limit > 0 {
        SetScrollInfo(GetDlgItem(hwnd, 170), SB_CTL, &bar, 0);
    } else {
        SetScrollInfo(
            GetDlgItem(hwnd, 170),
            SB_CTL,
            &SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                ..Default::default()
            },
            0,
        );
    }
    if old_font != font && !old_font.is_null() {
        DeleteObject(old_font);
    }
    InvalidateRect(hwnd, null(), 0);
}
pub(super) unsafe fn scroll(hwnd: HWND, command: i32, wheel: i32) {
    if !active() {
        return;
    }
    let changed = APP.with(|a| {
        let mut s = a.borrow_mut();
        if s.atlas.is_some() {
            return false;
        }
        let u = &mut s.ui;
        let page = (u.plan.bottom - u.plan.top - 35).max(65);
        let old = u.scroll;
        u.scroll = match command {
            SB_THUMBTRACK | SB_THUMBPOSITION => wheel,
            SB_ENDSCROLL => old,
            SB_TOP => 0,
            SB_BOTTOM => u.plan.limit(),
            SB_PAGEUP => old - page,
            SB_PAGEDOWN => old + page,
            SB_LINEUP => old - 40,
            SB_LINEDOWN => old + 40,
            _ => {
                u.rem += wheel * 74;
                let offset = u.rem / 120;
                u.rem %= 120;
                old - offset
            }
        }
        .clamp(0, u.plan.limit());
        old != u.scroll
    });
    if changed {
        reflow(hwnd);
    }
    if command != SB_ENDSCROLL {
        overlay::pulse(hwnd);
    }
}
pub(super) unsafe fn key(hwnd: HWND, msg: &MSG) -> bool {
    if msg.message == WM_MOUSEWHEEL && APP.with(|a| a.borrow().atlas.is_none()) {
        let id = GetDlgCtrlID(msg.hwnd);
        if matches!(id, 118 | 163 | 170)
            || GetParent(msg.hwnd) != hwnd && msg.hwnd != hwnd
            || combo(id) && SendMessageW(msg.hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0
        {
            return false;
        }
        scroll(hwnd, -1, (msg.wParam >> 16) as i16 as i32);
        return true;
    }
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return false;
    }
    let key = msg.wParam as i32;
    let f = GetFocus();
    let id = GetDlgCtrlID(f);
    if combo(id) && SendMessageW(f, CB_GETDROPPEDSTATE, 0, 0) != 0 {
        return false;
    }
    let (map, drawer, detail) = APP.with(|a| {
        let s = a.borrow();
        (s.atlas.is_some(), s.ui.plan.drawer, s.ui.page.detail())
    });
    if key == 27 {
        if map {
            apply(hwnd, 109)
        } else if drawer {
            apply(hwnd, 166)
        } else if detail {
            apply(hwnd, 165)
        }
        return true;
    }
    if msg.message == WM_SYSKEYDOWN && (49..=53).contains(&key) && !map {
        apply(hwnd, (key - 49 + 150) as usize);
        return true;
    }
    if msg.message != WM_KEYDOWN {
        return false;
    }
    if key == 13 && !matches!(id, 118 | 163) {
        if id > 0 && GetWindowLongW(f, GWL_STYLE) as u32 & 15 == BS_OWNERDRAW as u32 && !combo(id) {
            SendMessageW(f, BM_CLICK, 0, 0);
        }
        return true;
    }
    if !map && matches!(key, 35 | 36) && !controls::is_edit(id) && !combo(id) {
        scroll(hwnd, if key == 36 { SB_TOP } else { SB_BOTTOM }, 0);
        return true;
    }
    if !map && matches!(key, 33 | 34) && !matches!(id, 118 | 163) {
        scroll(hwnd, if key == 33 { SB_PAGEUP } else { SB_PAGEDOWN }, 0);
        return true;
    }
    if key != 9 {
        return false;
    }
    let reverse = GetKeyState(16) < 0;
    let mut items = APP.with(|a| a.borrow().ui.plan.controls.clone());
    items.retain(|t| t.id != 170 && IsWindowEnabled(GetDlgItem(hwnd, t.id)) != 0);
    if items.is_empty() {
        return true;
    }
    items.sort_by_key(|c| {
        (
            if c.fixed {
                if c.r.y < 105 || (150..=154).contains(&c.id) {
                    0
                } else {
                    2
                }
            } else {
                1
            },
            c.r.y,
            c.r.x,
        )
    });
    if reverse {
        items.reverse()
    }
    let t = items[items
        .iter()
        .position(|c| c.id == id)
        .map_or(0, |i| (i + 1) % items.len())];
    if !t.fixed {
        let changed = APP.with(|a| {
            let mut s = a.borrow_mut();
            let u = &mut s.ui;
            let old = u.scroll;
            if t.r.y - old < u.plan.top {
                u.scroll = t.r.y - u.plan.top - 12;
            } else if t.r.bottom() - old > u.plan.bottom {
                u.scroll = t.r.bottom() - u.plan.bottom + 12;
            }
            old != u.scroll
        });
        if changed {
            reflow(hwnd);
            overlay::pulse(hwnd);
        }
    }
    SetFocus(GetDlgItem(hwnd, t.id));
    true
}

impl Ui {
    pub(super) fn clear_preview(&mut self) {
        self.pending = None;
        self.preview = None;
        self.scanned.clear();
    }
}

fn score_text(file: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let limit = 32 * 1024 * 1024;
    std::fs::File::open(file)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit as usize {
        return Err("指标文件超过 32 MiB，请直接打开原始报告。".into());
    }
    let doc: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let mut body = String::new();
    for name in MODELS {
        let Some(raw) = doc[*name]["out_of_fold"]["raw"].as_object() else {
            continue;
        };
        let values = raw
            .iter()
            .filter_map(|(metric, v)| {
                if metric.len() > 64 {
                    return None;
                }
                let value = match v {
                    serde_json::Value::Null => "缺失".to_string(),
                    serde_json::Value::Number(n) => n.to_string(),
                    _ => return None,
                };
                Some(format!("    {metric}\t{value}"))
            })
            .take(80)
            .collect::<Vec<_>>();
        if !values.is_empty() {
            body += &format!("\r\n\r\n{name}\r\n{}", values.join("\r\n"));
        }
    }
    if body.is_empty() {
        return Err("未找到折外评分。请选择单次建模结果中的 metrics.json。".into());
    }
    Ok(format!("文件来源    {}{body}", file.display()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_scores_have_an_explicit_source_and_ignore_training_values() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("metrics.json");
        std::fs::write(&file,r#"{"GLM":{"out_of_fold":{"raw":{"AUCroc":0.82,"TSS":null}},"calibration":{"raw":{"AUCroc":0.95}}}}"#).unwrap();
        let text = score_text(&file).unwrap();
        assert!(
            text.contains("metrics.json")
                && text.contains("GLM")
                && text.contains("0.82")
                && !text.contains("0.95")
        );
        std::fs::write(&file, r#"{"GLM":{"calibration":{"raw":{"TSS":1}}}}"#).unwrap();
        assert!(score_text(&file).is_err());
    }
    #[test]
    fn preview_reads_real_headers_and_caps_the_excerpt() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("样本.csv");
        for species in ["物种", "species", "scientificName"] {
            std::fs::write(
                &file,
                format!(
                    "{species},var_x,tag\n{}",
                    (0..18)
                        .map(|i| format!("试样,{i},row-{i}\n"))
                        .collect::<String>()
                ),
            )
            .unwrap();
            let p = inspect(&file).unwrap();
            assert_eq!(p.rows, 18);
            assert_eq!(p.species, "试样");
            assert!(p.text.contains("row-11") && !p.text.contains("row-12"));
            assert_eq!(p.fields, ["var_x"]);
        }
    }
}
