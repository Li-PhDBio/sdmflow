//! 控件编号保持稳定。控件只创建一次，位置由 layout 统一计算。
use super::*;
use windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT;
pub(super) unsafe fn create(hwnd: HWND, module: HINSTANCE) {
    let create = |id: i32, class: &str, title: &str, style: u32| {
        CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(title).as_ptr(),
            WS_CHILD | WS_TABSTOP | style,
            0,
            0,
            1,
            1,
            hwnd,
            id as HMENU,
            module,
            null(),
        )
    };
    for (id, title) in [
        (1, "选择记录表"),
        (2, "选择图层"),
        (3, "开始建模 / 续跑"),
        (4, "打开工程"),
        (5, "另存工程"),
        (6, "选择掩膜"),
        (7, "清除"),
        (8, "添加情景"),
        (9, "清空情景"),
        (10, "取消任务"),
        (24, "同像元去重"),
        (47, "内层调参"),
        (48, "加载模型投影"),
        (49, "结果目录"),
        (50, "查看报告与图表"),
        (51, "选择 CSV"),
        (52, "清除"),
        (54, "公式与树参数"),
        (58, "双变量响应"),
        (75, "训练折选择 TSS 阈值"),
        (76, "其他模型与调参"),
        (92, "重置模型参数"),
        (94, "集成成员与筛选"),
        (102, "从已有结果重组并投影"),
        (103, "重置全部筛选"),
        (104, "查看地图"),
        (106, "放大"),
        (107, "缩小"),
        (108, "复位"),
        (109, "返回工程"),
        (110, "打开已有地图"),
        (111, "下一图层"),
        (116, "ODMAP 研究信息"),
        (119, "上一项"),
        (120, "下一项"),
        (121, "参数预设与校准"),
        (122, "按算法应用参考参数"),
        (125, "二元模型预测校准"),
        (126, "恢复本页默认值"),
        (127, "高级采样设置"),
        (128, "使用参考抽样规则"),
        (133, "仅核查并导出分折"),
        (134, "重置采样参数"),
        (136, "导出可迁移工程"),
        (137, "选择网格模板"),
        (138, "清除"),
        (139, "追加优先掩膜"),
        (140, "重新定位原始文件"),
        (141, "Bigboss（未设置）"),
        (144, "指标说明"),
        (178, "加入规则"),
        (180, "移除选中规则"),
        (181, "清空规则"),
        (182, "查看集成结果"),
        (183, "撤销规则操作"),
        (184, "二值与过滤"),
        (185, "变化配对"),
        (186, "已有模型批量投影"),
        (187, "查看投影结果"),
        (188, "清空二值指标"),
        (189, "清空过滤指标"),
        (192, "交换方向"),
        (193, "加入配对"),
        (195, "移除配对"),
        (196, "恢复自动比较"),
        (197, "选择当前输入"),
        (198, "清除当前输入"),
        (236, "选择结果目录"),
        (238, "加入成员"),
        (240, "移除成员"),
        (241, "恢复自动选择"),
        (243, "添加预测栈"),
        (245, "移除预测栈"),
        (246, "清空预测栈"),
        (247, "开始批量投影"),
    ] {
        let style = if matches!(id, 24 | 47 | 58 | 75 | 122 | 125 | 128 | 141) {
            BS_AUTOCHECKBOX
        } else {
            BS_OWNERDRAW
        };
        create(id, "BUTTON", title, style as u32);
    }
    for (i, name) in MODELS.iter().enumerate() {
        create(30 + i as i32, "BUTTON", name, BS_AUTOCHECKBOX as u32);
    }
    for first in [200, 220] {
        for (offset, metric) in sdmflow_desktop::project::PROJECTION_METRICS
            .iter()
            .enumerate()
        {
            create(
                first + offset as i32,
                "BUTTON",
                metric,
                BS_AUTOCHECKBOX as u32,
            );
        }
    }
    for (id, options) in [
        (11, RESPONSE),
        (12, CV),
        (14, WEIGHT),
        (15, PA),
        (17, &[]),
        (53, GROUP),
        (55, FORMULA),
        (57, FIXED),
        (89, BALANCE),
        (90, &[]),
        (93, ALIGN),
        (95, SOURCES),
        (96, &[]),
        (97, SUBSETS),
        (113, LOSSES),
        (123, ORDINAL),
        (142, DNN_RECIPE),
        (143, WORKERS),
        (105, &[]),
        (117, &[]),
        (174, &[]),
        (176, ensemble::MODES),
        (177, &[]),
        (179, &[]),
        (190, &[]),
        (191, &[]),
        (194, &[]),
        (237, &[]),
        (239, &[]),
        (244, &[]),
    ] {
        let c = create(id, "COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL);
        for (_, title) in options {
            SendMessageW(c, CB_ADDSTRING, 0, wide(title).as_ptr() as isize);
        }
        if id == 117 {
            for &(key, title) in protocol::FIELDS {
                SendMessageW(
                    c,
                    CB_ADDSTRING,
                    0,
                    wide(&format!("{key:02}   {title}")).as_ptr() as isize,
                );
            }
        }
    }
    for id in (1..=144).chain([175, 242]) {
        if !is_edit(id) {
            continue;
        }
        let style = if id == 118 {
            (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32
        } else {
            ES_AUTOHSCROLL as u32
        };
        let c = create(id, "EDIT", "", style);
        let max = match id {
            100 | 101 | 131 => 65534,
            118 => 8192,
            129 | 130 | 132 | 135 => 2048,
            59 | 91 => 1024,
            242 => 96,
            _ => 48,
        };
        SendMessageW(c, EM_SETLIMITTEXT, max, 0);
    }
    render::skin(hwnd);
    desk::extra(hwnd, module);
    overlay::install(hwnd);
    set_form(hwnd, &Project::default());
    let blank = read_form(hwnd)
        .ok()
        .and_then(|p| serde_json::to_vec(&p).ok())
        .unwrap_or_default();
    APP.with(|a| a.borrow_mut().blank_form = blank);
    update(hwnd)
}
pub(super) fn is_edit(id: i32) -> bool {
    matches!(id,13|16|18..=23|25..=29|44..=46|56|59..=74|77..=88|91|98..=101|112|114|115|118|124|129..=132|135|163|175|242)
}
