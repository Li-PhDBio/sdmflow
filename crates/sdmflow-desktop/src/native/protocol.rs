use super::*;

pub(super) const FIELDS: &[(usize, &str)] = &[
    (1, "研究标题"),
    (2, "作者"),
    (3, "联系方式"),
    (4, "研究链接"),
    (5, "建模目标"),
    (8, "研究地点"),
    (9, "研究区范围"),
    (10, "空间分辨率"),
    (11, "研究时段"),
    (12, "时间分辨率"),
    (13, "研究区边界"),
    (17, "研究假设"),
    (18, "模型假定"),
    (24, "代码可用性"),
    (25, "数据可用性"),
    (27, "分类学参考体系"),
    (28, "生态层次"),
    (29, "物种数据来源"),
    (30, "采样设计"),
    (33, "尺度变换"),
    (37, "物种记录误差与偏差"),
    (42, "预测变量数据来源"),
    (46, "预测变量覆盖时段"),
    (47, "预测变量时间分辨率"),
    (49, "预测变量误差与偏差"),
    (50, "降维方法"),
    (51, "投影数据来源"),
    (52, "投影空间范围"),
    (53, "投影空间分辨率"),
    (54, "投影时段"),
    (55, "投影时间分辨率"),
    (59, "变量预筛选"),
    (60, "多重共线性"),
    (64, "模型参数不确定性"),
    (69, "空间自相关"),
    (70, "时间自相关"),
    (71, "嵌套数据"),
    (77, "专家判断"),
    (81, "输入数据不确定性"),
    (82, "预测中的参数不确定性"),
    (83, "情景不确定性"),
];

pub(super) unsafe fn select(hwnd: HWND, id: usize) {
    let combo = GetDlgItem(hwnd, 117);
    let pos = SendMessageW(combo, CB_GETCURSEL, 0, 0);
    let i = match id {
        119 => pos - 1,
        120 => pos + 1,
        _ => pos,
    }
    .rem_euclid(FIELDS.len() as isize) as usize;
    SendMessageW(combo, CB_SETCURSEL, i, 0);
    let value = APP.with(|a| {
        let mut s = a.borrow_mut();
        s.loading_field = true;
        s.form.odmap.get(&FIELDS[i].0).cloned().unwrap_or_default()
    });
    SetWindowTextW(GetDlgItem(hwnd, 118), wide(&value).as_ptr());
    APP.with(|a| a.borrow_mut().loading_field = false);
    InvalidateRect(hwnd, null(), 0);
}
pub(super) unsafe fn edit(hwnd: HWND) {
    if !APP.with(|a| {
        let s = a.borrow();
        s.reporting && !s.loading_field
    }) {
        return;
    }
    let index = SendMessageW(GetDlgItem(hwnd, 117), CB_GETCURSEL, 0, 0) as usize;
    let Some(&(key, _)) = FIELDS.get(index) else {
        return;
    };
    let mut text = vec![0; 8193];
    let n = GetWindowTextW(GetDlgItem(hwnd, 118), text.as_mut_ptr(), 8193);
    let value = String::from_utf16_lossy(&text[..n.max(0) as usize]);
    APP.with(|a| {
        let mut s = a.borrow_mut();
        if value.trim().is_empty() {
            s.form.odmap.remove(&key);
        } else {
            s.form.odmap.insert(key, value);
        }
    });
    invalidate_results(hwnd);
    InvalidateRect(hwnd, null(), 0);
}
pub(super) unsafe fn paint_editor(dc: HDC, p: &Project) {
    panel(dc, 16, 81, 956, 562, 0xffffff);
    label(dc, 42, 97, 680, 33, 20, true, 0x625408, "ODMAP 研究信息");
    label(dc,42,152,876,42,15,false,0x595047,"选择一个字段并填写。切换字段时保留内容，随工程保存。软件会在建模时补充可从输入与结果确定的字段。");
    label(
        dc,
        42,
        267,
        860,
        27,
        15,
        true,
        0x40331a,
        &format!("已填写 {} / {} 个手动字段", p.odmap.len(), FIELDS.len()),
    );
    label(dc,42,536,880,64,15,false,0x595047,"未填写的字段在报告中标为待补充。内容会写入工程文件和导出报告，向他人分享前请核对作者、联系方式与数据权限。");
}
