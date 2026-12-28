//! Independent ensemble filters, edited separately from the baseline projection.
use super::*;
use sdmflow_desktop::project::EnsembleRule;
use serde::de::{self, Deserializer, MapAccess, Visitor};
use std::collections::BTreeMap;
use std::fmt;

const LIMIT: usize = 16;
pub(super) const MODES: &[(&str, &str)] = &[
    ("absolute", "绝对阈值 · 包含边界"),
    ("reference", "参考规则 · 严格比较"),
];

pub(super) fn methods(response: &str) -> Vec<(&'static str, &'static str)> {
    ENS.iter()
        .copied()
        .filter(|&(key, _)| match response {
            "binary" | "presence" => !matches!(key, "EMmode" | "EMfreq"),
            "multiclass" | "ordinal" => matches!(key, "EMmode" | "EMfreq"),
            _ => matches!(key, "EMmean" | "EMmedian" | "EMwmean"),
        })
        .collect()
}

fn metrics(response: &str) -> Vec<(&'static str, &'static str)> {
    metric_options(response, true)
        .into_iter()
        .filter(|(k, _)| *k != "auto")
        .collect()
}

fn is_error(metric: &str) -> bool {
    matches!(metric, "RMSE" | "MSE" | "MAE" | "Max_error")
}

fn summary(r: &EnsembleRule) -> String {
    let name = if r.metric == "user" {
        "自定义分数"
    } else {
        &r.metric
    };
    let filter = match r.threshold {
        None => format!("{name} · 不限阈值"),
        Some(v) if r.mode == "reference" && is_error(name) => format!("{name} < 组内最优值 + {v}"),
        Some(v) if r.mode == "reference" && matches!(name, "FAR" | "POFD" | "BIAS" | "OR") => {
            format!("{name} 参考分 > {v}")
        }
        Some(v) if r.mode == "reference" => format!("{name} > {v}"),
        Some(v) if name == "BIAS" => format!("|BIAS − 1| ≤ {v}"),
        Some(v) if is_error(name) || matches!(name, "FAR" | "POFD") => format!("{name} ≤ {v}"),
        Some(v) => format!("{name} ≥ {v}"),
    };
    let method = ENS
        .iter()
        .find(|&&(id, _)| id == r.method)
        .map_or(r.method.as_str(), |(_, label)| *label);
    format!("{filter}　·　{method}")
}

#[derive(Default)]
pub(super) struct Editor {
    response: String,
    pub(super) rules: Vec<EnsembleRule>,
    history: Vec<Vec<EnsembleRule>>,
}

impl Editor {
    fn reset(&mut self, response: &str, rules: &[EnsembleRule]) {
        self.response = response.to_owned();
        self.rules = rules.to_vec();
        self.history.clear();
    }
    pub(super) fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    fn remember(&mut self) {
        if self.history.len() >= 32 {
            self.history.remove(0);
        }
        self.history.push(self.rules.clone());
    }
    fn compatible(&self, response: &str) -> bool {
        self.rules.iter().all(|r| r.validate(response).is_ok())
    }
    fn add(&mut self, rule: EnsembleRule) -> Result<(), String> {
        if self.rules.len() >= LIMIT {
            return Err("最多可添加 16 条规则，请先移除一条。".into());
        }
        if self
            .rules
            .iter()
            .any(|r| r.metric == rule.metric && r.method == rule.method)
        {
            return Err("该指标和集成方法已有规则。要修改阈值，请先移除原规则。".into());
        }
        rule.validate(&self.response)?;
        self.remember();
        self.rules.push(rule);
        Ok(())
    }
    fn remove(&mut self, index: usize) -> Result<EnsembleRule, String> {
        if index >= self.rules.len() {
            return Err("请先选择要移除的规则。".into());
        }
        self.remember();
        Ok(self.rules.remove(index))
    }
    fn clear(&mut self) -> Result<(), String> {
        if self.rules.is_empty() {
            return Err("尚未添加规则。".into());
        }
        self.remember();
        self.rules.clear();
        Ok(())
    }
    fn undo(&mut self) -> Result<(), String> {
        self.rules = self.history.pop().ok_or("没有可撤销的规则操作。")?;
        Ok(())
    }
}

// The legacy JSON path needs a visitor because serde's default map decoder overwrites repeated keys.
fn put_score(map: &mut BTreeMap<String, f64>, key: String, value: f64) -> Result<(), String> {
    if key.trim().is_empty() || !value.is_finite() {
        return Err("成员名不能为空，评分必须是有限数值。".into());
    }
    if map.contains_key(&key) {
        return Err(format!("成员 {key} 的分数重复。"));
    }
    map.insert(key, value);
    Ok(())
}
struct ScoreMap;
impl<'de> Visitor<'de> for ScoreMap {
    type Value = BTreeMap<String, f64>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("以成员名为键、数值为分数的 JSON 对象")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut input: M) -> Result<Self::Value, M::Error> {
        let mut out = BTreeMap::new();
        while let Some((key, value)) = input.next_entry::<String, f64>()? {
            put_score(&mut out, key, value).map_err(de::Error::custom)?;
        }
        Ok(out)
    }
}
pub(super) fn parse_scores(text: &str) -> Result<BTreeMap<String, f64>, String> {
    let text = text.trim();
    if text.starts_with('{') {
        let mut reader = serde_json::Deserializer::from_str(text);
        let error = |e| format!("自定义评分格式错误：{e}");
        let out = reader.deserialize_map(ScoreMap).map_err(error)?;
        reader.end().map_err(error)?;
        return Ok(out);
    }
    let mut out = BTreeMap::new();
    if !text.is_empty() {
        for item in text.split([',', '，', ';', '；', '\n']) {
            let (name, score) = item
                .split_once('=')
                .ok_or("请按“成员名=分数”填写，多项用逗号分隔。")?;
            let score = score.trim().parse().map_err(|_| "自定义评分须为数字。")?;
            put_score(&mut out, name.trim().to_owned(), score)?;
        }
    }
    Ok(out)
}

unsafe fn select(hwnd: HWND, id: i32, index: usize) {
    SendMessageW(GetDlgItem(hwnd, id), CB_SETCURSEL, index, 0);
}
unsafe fn index(hwnd: HWND, id: i32) -> usize {
    SendMessageW(GetDlgItem(hwnd, id), CB_GETCURSEL, 0, 0) as usize
}
unsafe fn fill(hwnd: HWND, id: i32, items: &[(&str, &str)], wanted: &str) {
    let ctrl = GetDlgItem(hwnd, id);
    SendMessageW(ctrl, CB_RESETCONTENT, 0, 0);
    for &(key, title) in items {
        let label = if id == 177 || (id == 174 && key != "user") {
            format!("{key} · {title}")
        } else {
            title.to_owned()
        };
        SendMessageW(ctrl, CB_ADDSTRING, 0, wide(&label).as_ptr() as isize);
    }
    select(
        hwnd,
        id,
        items
            .iter()
            .position(|&(key, _)| key == wanted)
            .unwrap_or(0),
    );
}
unsafe fn fill_list(hwnd: HWND, selected: usize) {
    let entries = APP.with(|a| a.borrow().editor.rules.clone());
    let ctrl = GetDlgItem(hwnd, 179);
    SendMessageW(ctrl, CB_RESETCONTENT, 0, 0);
    if entries.is_empty() {
        SendMessageW(
            ctrl,
            CB_ADDSTRING,
            0,
            wide("尚未添加独立规则").as_ptr() as isize,
        );
    } else {
        for (i, r) in entries.iter().enumerate() {
            let label = format!("{:02}　{}", i + 1, summary(r));
            SendMessageW(ctrl, CB_ADDSTRING, 0, wide(&label).as_ptr() as isize);
        }
    }
    select(hwnd, 179, selected.min(entries.len().saturating_sub(1)));
}
unsafe fn set_draft(hwnd: HWND, response: &str, entry: Option<&EnsembleRule>) {
    let preferred = match response {
        "binary" | "presence" => "AUCroc",
        "ordinal" | "multiclass" => "ACCURACY",
        _ => "RMSE",
    };
    fill(
        hwnd,
        174,
        &metrics(response),
        entry.map_or(preferred, |r| r.metric.as_str()),
    );
    fill(
        hwnd,
        177,
        &methods(response),
        entry.map_or("", |r| r.method.as_str()),
    );
    select(
        hwnd,
        176,
        usize::from(entry.is_some_and(|r| r.mode == "reference")),
    );
    let value = entry
        .and_then(|r| r.threshold)
        .map(|v| v.to_string())
        .unwrap_or_default();
    SetWindowTextW(GetDlgItem(hwnd, 175), wide(&value).as_ptr());
}
pub(super) unsafe fn load(hwnd: HWND, p: &Project) {
    APP.with(|a| a.borrow_mut().editor.reset(&p.response, &p.ensemble_rules));
    fill(hwnd, 17, &methods(&p.response), &p.ensemble);
    fill_list(hwnd, 0);
    select_rule(hwnd);
}
pub(super) unsafe fn reset(hwnd: HWND) {
    let response = APP.with(|a| a.borrow().editor.response.clone());
    APP.with(|a| a.borrow_mut().editor.reset(&response, &[]));
    set_draft(hwnd, &response, None);
    fill_list(hwnd, 0);
}

pub(super) unsafe fn change_response(hwnd: HWND, response: &str) -> bool {
    let (old, compatible, busy) = APP.with(|a| {
        let s = a.borrow();
        (
            s.editor.response.clone(),
            s.editor.compatible(response),
            s.task.is_some(),
        )
    });
    let incompatible_output = APP.with(|a| projection::incompatible(&a.borrow().form, response));
    let warning=match (compatible,incompatible_output) {
        (false,true)=>"继续将清空独立集成规则和不兼容的投影选项。取消会保留原响应和设置。",
        (true,true)=>"继续将清除与新响应不兼容的二值、过滤或变化配对选项。取消会保留原设置。",
        _=>"当前独立集成规则与新响应类型不兼容。继续会清空全部独立规则并切换响应类型。取消会保留原响应和设置。",
    };
    if busy
        || ((!compatible || incompatible_output)
            && MessageBoxW(
                hwnd,
                wide(warning).as_ptr(),
                wide("确认切换响应类型").as_ptr(),
                MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
            ) != IDOK)
    {
        select(
            hwnd,
            11,
            RESPONSE
                .iter()
                .position(|&(key, _)| key == old)
                .unwrap_or(0),
        );
        return false;
    }
    APP.with(|a| {
        let mut s = a.borrow_mut();
        if !compatible {
            s.editor.rules.clear();
        }
        s.editor.response = response.into();
        s.editor.history.clear();
    });
    fill(hwnd, 17, &methods(response), "");
    projection::change_response(hwnd, response);
    fill_list(hwnd, 0);
    select_rule(hwnd);
    true
}
unsafe fn draft(hwnd: HWND) -> Result<EnsembleRule, String> {
    let response = APP.with(|a| a.borrow().editor.response.clone());
    let key = |id, choices: &[(&str, &str)]| {
        choices
            .get(index(hwnd, id))
            .map(|&(k, _)| k.to_string())
            .ok_or("请选择指标、阈值模式和集成方法。")
    };
    let raw = desk::text(hwnd, 175);
    let threshold = if raw.trim().is_empty() {
        None
    } else {
        let number = raw
            .trim()
            .parse::<f64>()
            .map_err(|_| "阈值须为有限数值。")?;
        if !number.is_finite() {
            return Err("阈值须为有限数值。".into());
        }
        Some(number)
    };
    let mode = key(176, MODES)?;
    if mode == "reference" && !threshold.is_some_and(|x| x >= 0.) {
        return Err("参考规则须填写非负阈值或容差。".into());
    }
    Ok(EnsembleRule {
        metric: key(174, &metrics(&response))?,
        method: key(177, &methods(&response))?,
        mode,
        threshold,
    })
}

pub(super) unsafe fn edit(hwnd: HWND, id: usize) -> Result<(), String> {
    let mut picked = index(hwnd, 179);
    let mut removed = None;
    match id {
        178 => {
            let r = draft(hwnd)?;
            picked = APP.with(|a| {
                let mut s = a.borrow_mut();
                s.editor.add(r)?;
                Ok::<_, String>(s.editor.rules.len() - 1)
            })?;
        }
        180 => removed = Some(APP.with(|a| a.borrow_mut().editor.remove(picked))?),
        181 => APP.with(|a| a.borrow_mut().editor.clear())?,
        183 => APP.with(|a| a.borrow_mut().editor.undo())?,
        _ => return Err("未知的集成规则操作。".into()),
    }
    let (count, response) = APP.with(|a| {
        let s = a.borrow();
        (s.editor.rules.len(), s.editor.response.clone())
    });
    fill_list(hwnd, picked);
    if let Some(r) = removed {
        set_draft(hwnd, &response, Some(&r));
    } else if matches!(id, 181 | 183) {
        select_rule(hwnd);
    }
    invalidate_results(hwnd);
    APP.with(|a| a.borrow_mut().ui.error = false);
    info(if count == 0 {
        "独立规则已清空，恢复单项筛选。".to_owned()
    } else {
        format!("已设置 {count} 条独立集成规则，运行后可在“结果与报告”查看。")
    });
    Ok(())
}
pub(super) unsafe fn select_rule(hwnd: HWND) {
    let picked = index(hwnd, 179);
    let (response, active) = APP.with(|a| {
        let s = a.borrow();
        (
            s.editor.response.clone(),
            s.editor.rules.get(picked).cloned(),
        )
    });
    set_draft(hwnd, &response, active.as_ref());
}
pub(super) unsafe fn hint(hwnd: HWND, editor: &Editor) -> String {
    let metric = metrics(&editor.response)
        .get(index(hwnd, 174))
        .map_or("", |&(k, _)| k);
    let reference = index(hwnd, 176) == 1;
    let description = if reference && is_error(metric) {
        "填写非负容差。保留误差严格小于组内最优值加容差的成员，容差为 0 时无人入选。"
    } else if reference {
        "填写非负阈值。保留评分严格大于阈值的成员，等于阈值时排除。"
    } else if metric == "BIAS" {
        "阈值为 BIAS 偏离 1 的最大距离，包含边界，留空不限。"
    } else if is_error(metric) || matches!(metric, "FAR" | "POFD") {
        "保留评分小于或等于阈值的成员，留空不限。"
    } else {
        "保留评分大于或等于阈值的成员，留空不限。"
    };
    let mut result = description.to_owned();
    if reference && matches!(metric, "FAR" | "POFD" | "BIAS" | "OR") {
        let target = match metric {
            "BIAS" => "1",
            "OR" => "1,000,000",
            _ => "0",
        };
        result =
            format!("参考分 = 1 − |{metric} − {target}|。仅保留参考分严格大于所填非负阈值的成员。");
    }
    if matches!(metric, "AUCroc" | "AUCprg")
        && methods(&editor.response)
            .get(index(hwnd, 177))
            .is_some_and(|&(m, _)| m == "EMwmean")
    {
        result.push_str(" 按该指标加权时不纳入 SRE。");
    }
    if methods(&editor.response)
        .get(index(hwnd, 177))
        .is_some_and(|&(m, _)| m == "EMca")
    {
        result.push_str(if reference && matches!(metric, "AUCroc" | "TSS") {
            " 投票按成员的标定截断值二值化。"
        } else {
            " 投票使用手动二值阈值或已保存的自动阈值。"
        });
    }
    if metric == "user" {
        result.push_str(" 自定义分数在下方按成员名填写。");
    }
    if matches!(editor.response.as_str(), "multiclass" | "ordinal") {
        result.push_str(" 众数频率输出频率图，类别评分使用伴随的众数图。");
    }
    result
}

#[cfg(test)]
pub(super) unsafe fn exercise_window(hwnd: HWND, original: &Project) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    let control = |id| GetDlgItem(hwnd, id);
    let enabled = |id| IsWindowEnabled(control(id)) != 0;
    let select = |id, index| {
        assert_eq!(
            SendMessageW(control(id), CB_SETCURSEL, index, 0),
            index as isize
        );
        SendMessageW(
            hwnd,
            WM_COMMAND,
            ((CBN_SELCHANGE as usize) << 16) | id as usize,
            0,
        );
    };
    for id in 174..=183 {
        assert!(!control(id).is_null(), "missing control {id}");
    }
    assert!(original.ensemble_rules.is_empty());
    assert!(!enabled(182));
    let mut p = original.clone();
    p.selection_metric = Some("TSS".into());
    p.score_threshold = Some(0.22);
    set_form(hwnd, &p);
    update(hwnd);
    let tss = metrics(&p.response)
        .iter()
        .position(|&(id, _)| id == "TSS")
        .unwrap();
    select(174, tss);
    select(176, 1);
    assert!(command(hwnd, 178).is_err());
    assert!(read_form(hwnd).unwrap().ensemble_rules.is_empty());
    SetWindowTextW(control(175), wide("0.55").as_ptr());
    apply(hwnd, 178);
    let active = read_form(hwnd).unwrap();
    assert_eq!(active.ensemble_rules.len(), 1);
    assert_eq!(active.ensemble_rules[0].metric, "TSS");
    assert_eq!(active.ensemble_rules[0].mode, "reference");
    assert_eq!(active.ensemble_rules[0].threshold, Some(0.55));
    assert!(active.selection_metric.is_none() && active.score_threshold.is_none());
    assert!(!enabled(96) && !enabled(98));
    assert!(command(hwnd, 178).is_err());
    apply(hwnd, 180);
    assert!(enabled(96) && enabled(98));
    assert_eq!(read_form(hwnd).unwrap().score_threshold, Some(0.22));
    SetWindowTextW(control(175), wide("0.99").as_ptr());
    apply(hwnd, 183);
    assert_eq!(desk::text(hwnd, 175), "0.55");
    assert_eq!(index(hwnd, 176), 1);
    assert_eq!(
        read_form(hwnd).unwrap().ensemble_rules,
        active.ensemble_rules
    );
    apply(hwnd, 181);
    assert!(read_form(hwnd).unwrap().ensemble_rules.is_empty());
    let mut pair = active.clone();
    pair.ensemble_rules.push(EnsembleRule {
        metric: "AUCroc".into(),
        threshold: Some(0.77),
        method: "EMmedian".into(),
        mode: "absolute".into(),
    });
    set_form(hwnd, &pair);
    update(hwnd);
    assert_eq!(index(hwnd, 179), 0);
    assert_eq!(index(hwnd, 174), tss);
    assert_eq!(index(hwnd, 176), 1);
    assert_eq!(desk::text(hwnd, 175), "0.55");
    select(179, 1);
    assert_eq!(desk::text(hwnd, 175), "0.77");
    assert_eq!(index(hwnd, 176), 0);
    assert!(desk::text(hwnd, 177).starts_with("EMmedian"));
    assert_eq!(read_form(hwnd).unwrap().ensemble_rules, pair.ensemble_rules);
    apply(hwnd, 181);
    apply(hwnd, 183);
    assert_eq!(index(hwnd, 179), 0);
    assert_eq!(desk::text(hwnd, 175), "0.55");
    assert_eq!(read_form(hwnd).unwrap().ensemble_rules, pair.ensemble_rules);
    set_form(hwnd, &active);
    update(hwnd);
    assert!(!enabled(183));
    assert_eq!(
        read_form(hwnd).unwrap().ensemble_rules,
        active.ensemble_rules
    );
    select(11, 1);
    assert_eq!(desk::text(hwnd, 175), "0.55");
    assert_eq!(
        read_form(hwnd).unwrap().ensemble_rules,
        active.ensemble_rules
    );
    apply(hwnd, 103);
    assert!(read_form(hwnd).unwrap().ensemble_rules.is_empty());
    assert!(!enabled(183));
    for (idx, (response, _)) in RESPONSE.iter().enumerate() {
        select(11, idx);
        let expected = methods(response);
        for id in [17, 177] {
            assert_eq!(
                SendMessageW(control(id), CB_GETCOUNT, 0, 0),
                expected.len() as isize
            );
        }
        for (i, &(method, _)) in expected.iter().enumerate() {
            select(17, i);
            assert_eq!(read_form(hwnd).unwrap().ensemble, method);
        }
    }
    set_form(hwnd, original);
    update(hwnd);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(metric: &str, method: &str) -> EnsembleRule {
        EnsembleRule {
            metric: metric.into(),
            threshold: Some(0.4),
            method: method.into(),
            mode: "absolute".into(),
        }
    }

    #[test]
    fn choices_are_response_specific_and_match_the_engine() {
        for (response, _) in RESPONSE {
            let methods = methods(response);
            let keys = metrics(response);
            assert_eq!(
                methods.len(),
                match *response {
                    "presence" | "binary" => 4,
                    "ordinal" | "multiclass" => 2,
                    _ => 3,
                }
            );
            assert!(keys.iter().any(|(k, _)| *k == "user"));
            assert!(keys.iter().all(|(k, _)| !matches!(*k, "MPA" | "auto")));
            for &(method, _) in &methods {
                for &(metric, _) in &keys {
                    rule(metric, method).validate(response).unwrap();
                }
            }
        }
    }

    #[test]
    fn rules_reject_duplicates_before_mutation_and_show_unambiguous_bounds() {
        let mut editor = Editor::default();
        editor.reset("binary", &[]);
        let r = rule("TSS", "EMmean");
        editor.add(r.clone()).unwrap();
        let mut changed = r.clone();
        changed.threshold = Some(0.6);
        changed.mode = "reference".into();
        assert!(editor.add(changed.clone()).is_err());
        assert_eq!(editor.rules, [r.clone()]);
        assert!(summary(&r).contains('≥'));
        assert!(summary(&changed).contains('>'));
        changed.metric = "RMSE".into();
        assert!(summary(&changed).contains('<') && summary(&changed).contains("最优"));
        changed.metric = "FAR".into();
        assert!(summary(&changed).contains("参考分"));
        assert!(summary(&rule("BIAS", "EMmedian")).contains("≤"));
        assert!(summary(&rule("FAR", "EMmean")).contains("≤"));
        assert!(editor.compatible("presence"));
        assert!(!editor.compatible("ordinal"));
        editor.add(rule("TSS", "EMmedian")).unwrap();
        assert_eq!(editor.rules.len(), 2);
        editor.remove(0).unwrap();
        assert_eq!(editor.rules[0].method, "EMmedian");
        editor.clear().unwrap();
        assert!(editor.rules.is_empty());
        editor.undo().unwrap();
        assert_eq!(editor.rules[0].method, "EMmedian");
        editor.undo().unwrap();
        assert_eq!(editor.rules[0], r);
        editor.reset("count", &[]);
        assert!(editor.undo().is_err());
    }

    #[test]
    fn at_most_sixteen_independent_rules() {
        let mut e = Editor::default();
        e.reset("binary", &[]);
        for &(metric, _) in &metrics("binary") {
            for &(method, _) in &methods("binary") {
                if e.rules.len() == 16 {
                    assert!(e.add(rule(metric, method)).is_err());
                    assert_eq!(e.rules.len(), 16);
                    return;
                }
                e.add(rule(metric, method)).unwrap();
            }
        }
        panic!("insufficient distinct rule combinations");
    }

    #[test]
    fn scores_accept_original_json_or_assignments_without_silent_overwrites() {
        let json = parse_scores(r#"{"PA1_RUN1_GLM":0.875,"PA1_RUN1_SRE":-0.03}"#).unwrap();
        let plain = parse_scores("PA1_RUN1_GLM = 0.875，PA1_RUN1_SRE=-3e-2").unwrap();
        assert_eq!(json, plain);
        assert!(parse_scores("").unwrap().is_empty());
        for invalid in [
            "A=1, A=0",
            "A=NaN",
            "A=inf",
            "=1",
            "A=",
            "A=1=0",
            r#"{"A":1,"A":2}"#,
            r#"{"A":1,"\u0041":2}"#,
            r#"{"a": 0.5}[]"#,
        ] {
            assert!(parse_scores(invalid).is_err(), "{invalid}");
        }
    }
}
