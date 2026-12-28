//! Projection controls share the project data, not the source archive location.
use super::*;
use sdmflow_desktop::project::{self, PROJECTION_METRICS};

pub(super) const LAST: i32 = 247;
const CURRENT: &str = "current";

#[derive(Default)]
pub(super) struct Session {
    root: Option<PathBuf>,
    members: Vec<String>,
    response: String,
    nested: bool,
    batch_output: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Display {
    pub binary_count: usize,
    pub filter_count: usize,
    pub pair_count: usize,
    pub period_count: usize,
    pub stack_count: usize,
    pub member_count: usize,
    pub available: usize,
    pub root: String,
    pub binary: bool,
    pub change: bool,
    pub using_stacks: bool,
    pub batch_result: bool,
    pub batch_context: bool,
    pub archive_response: String,
    pub input_count: usize,
    pub members_valid: bool,
    pub current_environment: bool,
}

impl Display {
    pub fn subtitle(&self, ready: bool) -> &'static str {
        if self.batch_result && ready {
            "已生成批量结果"
        } else if self.root.is_empty() {
            "请选择来源目录"
        } else if !self.members_valid {
            "请核对所选成员"
        } else if self.input_count == 0 {
            "待添加投影输入"
        } else {
            "批量投影已就绪"
        }
    }
}

pub(super) fn metric_control(id: i32) -> bool {
    matches!(id,200..=215 | 220..=235)
}
fn is_binary(key: &str) -> bool {
    matches!(key, "presence" | "binary")
}
fn can_pair(key: &str) -> bool {
    is_binary(key) || key == "ordinal"
}
fn csv(files: &[PathBuf]) -> bool {
    files.len() == 1
        && files[0]
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("csv"))
}
fn rasters(files: &[PathBuf]) -> bool {
    !files.is_empty()
        && files.iter().all(|p| {
            p.extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("tif") || v.eq_ignore_ascii_case("tiff"))
        })
}
fn valid_inputs(files: &[PathBuf]) -> Result<(), String> {
    if !csv(files) && !rasters(files) {
        return Err("请选择多张 GeoTIFF 或单个 CSV，不能混选。".into());
    }
    Ok(())
}
fn periods(p: &Project, stacks: bool) -> Vec<String> {
    let mut result = vec![];
    let inputs = if stacks {
        &p.prediction_stacks
    } else {
        &p.scenarios
    };
    if if stacks {
        inputs.get(CURRENT).is_some_and(|files| rasters(files))
    } else {
        rasters(&p.layers)
    } {
        result.push(CURRENT.to_owned());
    }
    result.extend(
        inputs
            .iter()
            .filter(|(name, files)| name.as_str() != CURRENT && rasters(files))
            .map(|(name, _)| name.clone()),
    );
    result
}
fn period_name(name: &str) -> &str {
    if name == CURRENT {
        "当前（current）"
    } else {
        name
    }
}
fn append_pair(
    pairs: &mut Vec<[String; 2]>,
    available: &[String],
    pair: [String; 2],
) -> Result<(), String> {
    if !pair.iter().all(|n| available.contains(n)) {
        return Err("请选择已有的栅格情景。".into());
    }
    if pair[0] == pair[1] {
        return Err("起点和终点不能是同一情景。".into());
    }
    if pairs.contains(&pair) {
        return Err("已添加这一方向的配对。".into());
    }
    if pairs.len() >= 256 {
        return Err("最多可选择 256 个变化配对。".into());
    }
    pairs.push(pair);
    Ok(())
}
fn add_stack(p: &mut Project, label: &str, files: Vec<PathBuf>) -> Result<(), String> {
    valid_inputs(&files)?;
    let mut label = label.trim();
    if label.eq_ignore_ascii_case(CURRENT) {
        label = CURRENT;
    }
    if label != CURRENT {
        project::validate_scenario_name(label)?;
        if p.prediction_stacks
            .keys()
            .filter(|name| name.as_str() != CURRENT)
            .count()
            >= 64
        {
            return Err("已有预测栈最多支持 64 个其他情景。".into());
        }
    }
    if p.prediction_stacks
        .keys()
        .any(|key| key.to_uppercase() == label.to_uppercase())
    {
        return Err(format!(
            "已有名为“{label}”的预测栈，请使用其他名称或先移除原栈。"
        ));
    }
    p.prediction_stacks.insert(label.to_owned(), files);
    Ok(())
}

fn stack_context(s: &Screen) -> bool {
    !s.form.prediction_stacks.is_empty() && batch_context(s)
}
fn batch_context(s: &Screen) -> bool {
    s.ui.page == layout::Page::BatchProjection
        || s.projection.nested
        || (s.ui.page == layout::Page::Results
            && s.output.is_some()
            && s.output == s.projection.batch_output)
}
fn effective<'a>(s: &'a Screen, regular: &'a str) -> &'a str {
    if batch_context(s) && s.projection.root.is_some() {
        &s.projection.response
    } else {
        regular
    }
}
pub(super) fn inspect(s: &Screen, regular: &str) -> Display {
    let p = &s.form;
    let kind = effective(s, regular);
    let stacks = stack_context(s);
    Display {
        binary_count: p.binary_metrics.len(),
        filter_count: p.filter_metrics.len(),
        pair_count: p.range_pairs.len(),
        period_count: periods(p, stacks).len(),
        stack_count: p.prediction_stacks.len(),
        member_count: p.projection_members.len(),
        available: s.projection.members.len(),
        root: s
            .projection
            .root
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        binary: is_binary(kind),
        change: can_pair(kind),
        using_stacks: stacks,
        batch_result: s.output.is_some() && s.output == s.projection.batch_output,
        batch_context: batch_context(s),
        archive_response: RESPONSE
            .iter()
            .find(|(key, _)| *key == s.projection.response)
            .map_or("待选择", |(_, title)| *title)
            .into(),
        input_count: if stacks {
            p.prediction_stacks.len()
        } else {
            p.scenarios.len() + usize::from(!p.layers.is_empty())
        },
        members_valid: s.projection.root.is_some()
            && p.projection_members
                .iter()
                .all(|id| s.projection.members.contains(id)),
        current_environment: !p.layers.is_empty(),
    }
}

pub(super) fn allowed(s: &Screen, id: i32, regular: &str) -> bool {
    let p = &s.form;
    let kind = effective(s, regular);
    match id {
        188 => !p.binary_metrics.is_empty(),
        189 => !p.filter_metrics.is_empty(),
        190..=193 => can_pair(kind) && periods(p, stack_context(s)).len() >= 2,
        194..=196 => !p.range_pairs.is_empty(),
        198 => !p.layers.is_empty(),
        237 | 238 => {
            !s.projection.members.is_empty() && (id != 238 || p.projection_members.len() < 128)
        }
        239..=241 => !p.projection_members.is_empty(),
        244..=246 => !p.prediction_stacks.is_empty(),
        247 => s.projection.root.is_some() && has_inputs(p),
        _ if metric_control(id) => is_binary(kind),
        _ => true,
    }
}
fn has_inputs(p: &Project) -> bool {
    !p.layers.is_empty() || !p.scenarios.is_empty() || !p.prediction_stacks.is_empty()
}
pub(super) fn projection_only(p: &Project) -> bool {
    p.observations.as_os_str().is_empty() && (has_inputs(p) || !p.projection_members.is_empty())
}
unsafe fn select(hwnd: HWND, id: i32, index: usize) {
    SendMessageW(GetDlgItem(hwnd, id), CB_SETCURSEL, index, 0);
}
unsafe fn selected(hwnd: HWND, id: i32) -> usize {
    SendMessageW(GetDlgItem(hwnd, id), CB_GETCURSEL, 0, 0) as usize
}
unsafe fn options(hwnd: HWND, id: i32, names: &[String], empty: &str, pick: usize) {
    let c = GetDlgItem(hwnd, id);
    SendMessageW(c, CB_RESETCONTENT, 0, 0);
    if names.is_empty() {
        SendMessageW(c, CB_ADDSTRING, 0, wide(empty).as_ptr() as isize);
    } else {
        for name in names {
            SendMessageW(c, CB_ADDSTRING, 0, wide(name).as_ptr() as isize);
        }
    }
    select(hwnd, id, pick.min(names.len().saturating_sub(1)));
}
unsafe fn sync_metrics(hwnd: HWND) {
    let checks = APP.with(|a| {
        let s = a.borrow();
        (s.form.binary_metrics.clone(), s.form.filter_metrics.clone())
    });
    for (start, keys) in [(200, &checks.0), (220, &checks.1)] {
        for (offset, key) in PROJECTION_METRICS.iter().enumerate() {
            let on = keys.iter().any(|name| name == key);
            SendMessageW(
                GetDlgItem(hwnd, start + offset as i32),
                BM_SETCHECK,
                on as usize,
                0,
            );
        }
    }
}
unsafe fn sync_pairs(hwnd: HWND) {
    let (choices, pairs) = APP.with(|a| {
        let s = a.borrow();
        let choices = periods(&s.form, stack_context(&s))
            .iter()
            .map(|n| period_name(n).to_owned())
            .collect::<Vec<_>>();
        let entries = s
            .form
            .range_pairs
            .iter()
            .enumerate()
            .map(|(i, [from, to])| {
                format!("{}   {} → {}", i + 1, period_name(from), period_name(to))
            })
            .collect::<Vec<_>>();
        (choices, entries)
    });
    options(hwnd, 190, &choices, "尚无栅格情景", 0);
    options(hwnd, 191, &choices, "尚无栅格情景", 1);
    options(
        hwnd,
        194,
        &pairs,
        "自动比较当前与其他栅格情景",
        pairs.len().saturating_sub(1),
    );
}
unsafe fn sync_batch(hwnd: HWND) {
    let (selected, stacks) = APP.with(|a| {
        let s = a.borrow();
        let stacks = s
            .form
            .prediction_stacks
            .iter()
            .map(|(n, files)| {
                format!(
                    "{}  ·  {}",
                    period_name(n),
                    if csv(files) {
                        "CSV 表格".into()
                    } else {
                        format!("{} 张栅格", files.len())
                    }
                )
            })
            .collect::<Vec<_>>();
        (s.form.projection_members.clone(), stacks)
    });
    options(
        hwnd,
        239,
        &selected,
        "自动使用归档中的主模型",
        selected.len().saturating_sub(1),
    );
    options(
        hwnd,
        244,
        &stacks,
        "没有预测栈，本批使用环境变量",
        stacks.len().saturating_sub(1),
    );
}
pub(super) unsafe fn load(hwnd: HWND, p: &Project) {
    APP.with(|a| {
        let mut s = a.borrow_mut();
        s.projection = Session::default();
        s.form.binary_metrics.clone_from(&p.binary_metrics);
        s.form.filter_metrics.clone_from(&p.filter_metrics);
        s.form.range_pairs.clone_from(&p.range_pairs);
        s.form.projection_members.clone_from(&p.projection_members);
        s.form.prediction_stacks.clone_from(&p.prediction_stacks);
    });
    sync_metrics(hwnd);
    sync_batch(hwnd);
    options(hwnd, 237, &[], "先选择已有结果目录", 0);
    SetWindowTextW(
        GetDlgItem(hwnd, 242),
        wide(if p.prediction_stacks.is_empty() {
            "current"
        } else {
            ""
        })
        .as_ptr(),
    );
}

pub(super) fn incompatible(p: &Project, kind: &str) -> bool {
    (!is_binary(kind) && (!p.binary_metrics.is_empty() || !p.filter_metrics.is_empty()))
        || (!can_pair(kind) && !p.range_pairs.is_empty())
}
pub(super) unsafe fn change_response(hwnd: HWND, kind: &str) {
    APP.with(|a| {
        let mut s = a.borrow_mut();
        if !is_binary(kind) {
            s.form.binary_metrics.clear();
            s.form.filter_metrics.clear();
        }
        if !can_pair(kind) {
            s.form.range_pairs.clear();
        }
    });
    sync_metrics(hwnd);
}

pub(super) fn prune(s: &mut Screen) {
    if s.form.range_pairs.is_empty() {
        return;
    }
    let env = periods(&s.form, false);
    let stacks = periods(&s.form, true);
    let old = s.form.range_pairs.len();
    s.form.range_pairs.retain(|pair| {
        pair.iter().all(|v| env.contains(v)) || pair.iter().all(|v| stacks.contains(v))
    });
    let count = old - s.form.range_pairs.len();
    if count > 0 {
        s.status = format!("已同步移除 {count} 组不再有效的变化配对。");
    }
}
pub(super) fn navigate(s: &mut Screen, next: layout::Page) {
    use layout::Page::*;
    s.projection.nested = matches!(next, RangePairs | OutputOptions)
        && (s.ui.page == BatchProjection || s.projection.nested);
}
pub(super) fn return_page(s: &Screen) -> layout::Page {
    if s.projection.nested {
        layout::Page::BatchProjection
    } else {
        s.ui.back
    }
}
pub(super) unsafe fn refresh_page(hwnd: HWND, page: layout::Page) {
    if page == layout::Page::RangePairs {
        sync_pairs(hwnd);
    }
    if page == layout::Page::BatchProjection {
        sync_batch(hwnd);
    }
}

fn batch_changed(hwnd: HWND) {
    let old_batch = APP.with(|a| {
        let s = a.borrow();
        s.output.is_some() && s.output == s.projection.batch_output
    });
    if old_batch {
        unsafe { invalidate_results(hwnd) };
    }
}
unsafe fn choose_source(hwnd: HWND) -> Result<(), String> {
    let Some(dir) = choose_folder(hwnd, "选择训练或重组结果根目录。软件会读取成员清单。")?
    else {
        return Ok(());
    };
    let members = project::projection_catalog(&dir).map_err(|e| e.to_string())?;
    let response = project::projection_response(&dir).map_err(|e| e.to_string())?;
    options(hwnd, 237, &members, "没有可选成员", 0);
    let missing = APP.with(|a| {
        let mut s = a.borrow_mut();
        let missing = s
            .form
            .projection_members
            .iter()
            .filter(|item| !members.contains(item))
            .count();
        s.projection.root = Some(dir);
        s.projection.members = members;
        s.projection.response = response;
        missing
    });
    batch_changed(hwnd);
    if missing > 0 {
        desk::failure(format!(
            "已选成员中有 {missing} 项不属于本次归档。请移除这些编号或恢复自动选择。"
        ));
    } else {
        info("已载入成员清单。可选择指定成员，或直接使用主模型。");
    }
    Ok(())
}

unsafe fn start_batch(hwnd: HWND) -> Result<(), String> {
    let mut settings = read_form(hwnd)?;
    let (root, kind) = APP.with(|a| {
        let s = a.borrow();
        let dir = s.projection.root.clone().ok_or("请先选择已有结果目录。")?;
        for item in &settings.projection_members {
            if !s.projection.members.contains(item) {
                return Err(format!("当前归档没有成员 {item}，请移除或恢复自动选择。"));
            }
        }
        Ok::<_, String>((dir, s.projection.response.clone()))
    })?;
    if !has_inputs(&settings) {
        return Err("请添加待投影环境层或已有预测栈。".into());
    }
    if incompatible(&settings, &kind) {
        return Err("归档响应不支持当前附加输出或变化配对，请清除不兼容的选择。".into());
    }
    settings.response = kind;
    let valid = periods(&settings, !settings.prediction_stacks.is_empty());
    for name in settings.range_pairs.iter().flatten() {
        if !valid.contains(name) {
            return Err(format!(
                "变化配对中的“{name}”不在本批栅格输入中，请调整配对。"
            ));
        }
    }
    let parent = root.parent().ok_or("请使用有父目录的结果文件夹。")?;
    let output = parent.join(format!(
        "Sdmflow-Projection-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis()
    ));
    APP.with(|a| {
        let mut s = a.borrow_mut();
        s.result = None;
        s.output = Some(output.clone());
        s.projection.batch_output = Some(output.clone());
        s.status = "正在批量投影…".into();
        s.progress = Progress::default();
        let progress = s.progress.clone();
        s.task = Some(std::thread::spawn(move || {
            project::project_batch(&root, &settings, &output, &progress).map_err(|e| e.to_string())
        }));
    });
    Ok(())
}

unsafe fn change_metrics(hwnd: HWND, id: i32) -> Result<(), String> {
    let binary = id == 188 || (200..=215).contains(&id);
    let checked = SendMessageW(GetDlgItem(hwnd, id), BM_GETCHECK, 0, 0) == 1;
    APP.with(|a| {
        let mut s = a.borrow_mut();
        let keys = if binary {
            &mut s.form.binary_metrics
        } else {
            &mut s.form.filter_metrics
        };
        if id == 188 || id == 189 {
            keys.clear();
        } else {
            let first = if binary { 200 } else { 220 };
            let key = PROJECTION_METRICS[(id - first) as usize];
            if checked {
                if !keys.iter().any(|k| k == key) {
                    keys.push(key.into());
                }
            } else {
                keys.retain(|k| k != key);
            }
        }
    });
    if id < 200 {
        sync_metrics(hwnd);
    }
    invalidate_results(hwnd);
    info("已更新附加输出。常规二值与过滤结果仍会保留。");
    Ok(())
}
unsafe fn change_pairs(hwnd: HWND, id: i32) -> Result<(), String> {
    let (start, end) = (selected(hwnd, 190), selected(hwnd, 191));
    if id == 192 {
        select(hwnd, 190, end);
        select(hwnd, 191, start);
        return Ok(());
    }
    let remove = selected(hwnd, 194);
    let pairs = APP.with(|a| {
        let mut s = a.borrow_mut();
        match id {
            193 => {
                let keys = periods(&s.form, stack_context(&s));
                let item = |i| keys.get(i).cloned().ok_or("请选择两个栅格情景。");
                append_pair(&mut s.form.range_pairs, &keys, [item(start)?, item(end)?])?;
            }
            195 => {
                if remove >= s.form.range_pairs.len() {
                    return Err("请先选择要移除的配对。".to_owned());
                }
                s.form.range_pairs.remove(remove);
            }
            196 => s.form.range_pairs.clear(),
            _ => return Err("未知的配对操作。".to_owned()),
        }
        Ok(s.form.range_pairs.len())
    })?;
    sync_pairs(hwnd);
    select(hwnd, 190, start);
    select(hwnd, 191, end);
    invalidate_results(hwnd);
    info(if pairs == 0 {
        "已恢复默认变化比较。".into()
    } else {
        format!("已指定 {pairs} 个变化配对，仅计算这些方向。")
    });
    Ok(())
}
unsafe fn change_members(hwnd: HWND, id: i32) -> Result<(), String> {
    let add = selected(hwnd, 237);
    let remove = selected(hwnd, 239);
    let count = APP.with(|a| {
        let mut s = a.borrow_mut();
        match id {
            238 => {
                let picked = s
                    .projection
                    .members
                    .get(add)
                    .ok_or("请选择可用成员。")?
                    .clone();
                let v = &mut s.form.projection_members;
                if v.contains(&picked) {
                    return Err("该成员已加入。".to_owned());
                }
                if v.len() >= 128 {
                    return Err("最多选择 128 个成员。".to_owned());
                }
                v.push(picked);
            }
            240 => {
                if remove >= s.form.projection_members.len() {
                    return Err("请先选择已加入的成员。".to_owned());
                }
                s.form.projection_members.remove(remove);
            }
            241 => s.form.projection_members.clear(),
            _ => return Err("未知的成员操作。".to_owned()),
        }
        Ok(s.form.projection_members.len())
    })?;
    batch_changed(hwnd);
    sync_batch(hwnd);
    info(if count == 0 {
        "已恢复自动选择主模型。".into()
    } else {
        format!("已选择 {count} 个投影成员。")
    });
    Ok(())
}

unsafe fn change_stacks(hwnd: HWND, id: i32) -> Result<(), String> {
    let remove = selected(hwnd, 244);
    let label = desk::text(hwnd, 242);
    let inputs = if id == 243 {
        if label.trim().is_empty() {
            return Err("请先填写预测栈名称，当前期使用 current。".into());
        }
        let files = choose(hwnd, 243);
        if files.is_empty() {
            return Ok(());
        }
        files
    } else {
        Vec::new()
    };
    APP.with(|a| {
        let mut s = a.borrow_mut();
        match id {
            243 => add_stack(&mut s.form, &label, inputs)?,
            245 => {
                let key = s
                    .form
                    .prediction_stacks
                    .keys()
                    .nth(remove)
                    .cloned()
                    .ok_or("请选择要移除的预测栈。")?;
                s.form.prediction_stacks.remove(&key);
            }
            246 => s.form.prediction_stacks.clear(),
            _ => return Err("未知的预测栈操作。".to_owned()),
        }
        s.status = if s.form.prediction_stacks.is_empty() {
            "预测栈已清空，批量投影使用环境变量。".into()
        } else {
            format!(
                "共 {} 个预测栈，本批不读取环境图层。",
                s.form.prediction_stacks.len()
            )
        };
        prune(&mut s);
        Ok(())
    })?;
    batch_changed(hwnd);
    sync_batch(hwnd);
    if id == 243 || id == 246 {
        SetWindowTextW(
            GetDlgItem(hwnd, 242),
            wide(if id == 243 { "" } else { "current" }).as_ptr(),
        );
    }
    Ok(())
}

pub(super) unsafe fn action(hwnd: HWND, id: i32) -> Result<(), String> {
    APP.with(|a| a.borrow_mut().ui.error = false);
    match id {
        188 | 189 | 200..=215 | 220..=235 => change_metrics(hwnd, id),
        192 | 193 | 195 | 196 => change_pairs(hwnd, id),
        197 | 198 => {
            let files = if id == 197 {
                let paths = choose(hwnd, 197);
                if paths.is_empty() {
                    return Ok(());
                }
                valid_inputs(&paths)?;
                paths
            } else {
                Vec::new()
            };
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.form.layers = files;
                if id == 197 {
                    s.form.table_columns.clear();
                }
                s.result = None;
                s.output = None;
                s.status = if id == 197 {
                    "已更新当前环境输入。".into()
                } else {
                    "已清除当前环境输入。".into()
                };
                prune(&mut s);
            });
            Ok(())
        }
        236 => choose_source(hwnd),
        238 | 240 | 241 => change_members(hwnd, id),
        243 | 245 | 246 => change_stacks(hwnd, id),
        247 => start_batch(hwnd),
        _ => Err("未知投影操作。".into()),
    }
}

#[cfg(test)]
pub(super) unsafe fn exercise_window(hwnd: HWND, original: &Project) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    let control = |id| GetDlgItem(hwnd, id);
    let available = |id| IsWindowEnabled(control(id)) != 0;
    for id in (184..=196).chain(200..=215).chain(220..=247) {
        assert!(!control(id).is_null(), "missing projection control {id}");
    }
    assert!(original.binary_metrics.is_empty() && original.filter_metrics.is_empty());
    assert!(original.range_pairs.is_empty() && original.prediction_stacks.is_empty());
    assert!(!available(187) && !available(247));
    let mut p = original.clone();
    p.binary_metrics = vec!["TSS".into(), "KAPPA".into()];
    p.filter_metrics = vec!["TSS".into(), "MPA".into()];
    p.layers = vec!["current/x.tif".into()];
    p.scenarios.insert("A".into(), vec!["a/x.tif".into()]);
    p.scenarios.insert("B".into(), vec!["b/x.tif".into()]);
    p.range_pairs = vec![["A".into(), "B".into()]];
    p.projection_members = vec!["PA1_allRun_GLM".into()];
    p.prediction_stacks
        .insert("current".into(), vec!["stack/GLM.tif".into()]);
    APP.with(|a| a.borrow_mut().form = p.clone());
    set_form(hwnd, &p);
    update(hwnd);
    apply(hwnd, 153);
    apply(hwnd, 184);
    assert_eq!(SendMessageW(control(200), BM_GETCHECK, 0, 0), 1);
    assert_eq!(SendMessageW(control(235), BM_GETCHECK, 0, 0), 1);
    apply(hwnd, 188);
    let cleared = read_form(hwnd).unwrap();
    assert!(cleared.binary_metrics.is_empty());
    assert_eq!(cleared.filter_metrics, p.filter_metrics);
    SendMessageW(control(200), BM_CLICK, 0, 0);
    assert_eq!(read_form(hwnd).unwrap().binary_metrics, ["TSS"]);
    apply(hwnd, 189);
    assert!(read_form(hwnd).unwrap().filter_metrics.is_empty());
    assert_eq!(read_form(hwnd).unwrap().binary_metrics, ["TSS"]);
    apply(hwnd, 165);
    apply(hwnd, 185);
    SendMessageW(control(190), CB_SETCURSEL, 1, 0);
    SendMessageW(control(191), CB_SETCURSEL, 2, 0);
    assert!(command(hwnd, 193).is_err());
    apply(hwnd, 192);
    apply(hwnd, 193);
    assert_eq!((selected(hwnd, 190), selected(hwnd, 191)), (2, 1));
    let configured = read_form(hwnd).unwrap();
    assert_eq!(configured.range_pairs.len(), 2);
    assert_eq!(configured.range_pairs[1], ["B", "A"]);
    assert_eq!(configured.prediction_stacks, p.prediction_stacks);
    assert_eq!(configured.projection_members, p.projection_members);
    apply(hwnd, 196);
    assert!(read_form(hwnd).unwrap().range_pairs.is_empty());
    apply(hwnd, 165);
    apply(hwnd, 186);
    apply(hwnd, 241);
    assert!(read_form(hwnd).unwrap().projection_members.is_empty());
    assert_eq!(
        read_form(hwnd).unwrap().prediction_stacks,
        p.prediction_stacks
    );
    apply(hwnd, 246);
    assert!(read_form(hwnd).unwrap().prediction_stacks.is_empty());
    apply(hwnd, 150);
    APP.with(|a| a.borrow_mut().form = original.clone());
    set_form(hwnd, original);
    update(hwnd);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_status_does_not_reuse_an_unrelated_training_result() {
        let mut d = Display {
            batch_context: true,
            ..Default::default()
        };
        assert_eq!(d.subtitle(true), "请选择来源目录");
        d.root = "archive".into();
        d.members_valid = true;
        assert_eq!(d.subtitle(true), "待添加投影输入");
        d.input_count = 1;
        assert_eq!(d.subtitle(true), "批量投影已就绪");
        d.batch_result = true;
        assert_eq!(d.subtitle(true), "已生成批量结果");
    }
    #[test]
    fn pair_identity_preserves_direction_and_does_not_support_table_comparison() {
        let mut p = Project::default();
        p.layers = vec!["current/t.tif".into()];
        for name in ["a", "b"] {
            p.scenarios
                .insert(name.into(), vec![Path::new(name).join("t.tif")]);
        }
        p.scenarios.insert("table".into(), vec!["data.csv".into()]);
        let choices = periods(&p, false);
        assert_eq!(choices, ["current", "a", "b"]);
        let mut pairs = vec![];
        for pair in [["current", "a"], ["a", "b"], ["b", "a"], ["a", "current"]] {
            append_pair(&mut pairs, &choices, pair.map(String::from)).unwrap();
        }
        for pair in [["b", "b"], ["a", "b"], ["a", "other"]] {
            assert!(append_pair(&mut pairs, &choices, pair.map(String::from)).is_err());
        }
        assert_eq!(pairs.len(), 4);
        pairs.resize(256, ["a".into(), "b".into()]);
        assert!(append_pair(&mut pairs, &choices, ["b".into(), "current".into()]).is_err());
    }
    #[test]
    fn prediction_stacks_keep_their_own_names_and_reject_partial_replacements() {
        let mut p = Project::default();
        let rasters = vec![PathBuf::from("a/GLM.tif"), "a/SRE.tif".into()];
        add_stack(&mut p, "current", rasters.clone()).unwrap();
        assert!(add_stack(&mut p, "CURRENT", vec!["new.csv".into()]).is_err());
        assert!(add_stack(&mut p, "folds", rasters.clone()).is_err());
        assert!(add_stack(&mut p, "mix", vec!["a.csv".into(), "a/GLM.tif".into()]).is_err());
        assert_eq!(p.prediction_stacks["current"], rasters);
        assert_eq!(periods(&p, true), ["current"]);
        assert!(periods(&p, false).is_empty());
        add_stack(&mut p, "future", vec!["future.csv".into()]).unwrap();
        assert_eq!(periods(&p, true), ["current"]);
    }
}
