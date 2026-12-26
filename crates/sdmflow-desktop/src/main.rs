#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args_os().skip(1);
    if let Some(flag) = args.next() {
        if flag == "--metrics" {
            let (Some(kind), Some(path)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            if args.next().is_some() {
                std::process::exit(2)
            }
            if let Err(error) = sdmflow_desktop::project::export_metric_guide(
                &kind.to_string_lossy(),
                path.as_ref(),
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
        if flag == "--recover" {
            let (Some(dir), Some(out)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            let mut candidates = args.map(PathBuf::from).collect::<Vec<_>>();
            if candidates.is_empty() {
                std::process::exit(2)
            }
            if let Err(e) = sdmflow_desktop::project::recover_portable(
                dir.as_ref(),
                out.as_ref(),
                &Default::default(),
                |_| std::mem::take(&mut candidates),
            ) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
        if flag == "--portable" {
            let (Some(dir), Some(out)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            if let Err(e) = sdmflow_desktop::project::export_portable(
                dir.as_ref(),
                out.as_ref(),
                &Default::default(),
            ) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
        if flag == "--assemble" {
            let (Some(source), Some(settings), Some(out)) = (args.next(), args.next(), args.next())
            else {
                std::process::exit(2)
            };
            let paths = args.map(PathBuf::from).collect::<Vec<_>>();
            let project = sdmflow_desktop::project::Project::load(settings.as_ref());
            if let Err(e) = project.and_then(|p| {
                sdmflow_desktop::project::reassemble(
                    source.as_ref(),
                    &p,
                    &paths,
                    out.as_ref(),
                    &Default::default(),
                )
            }) {
                eprintln!("{e}");
                std::process::exit(1)
            }
            return;
        }
        if flag == "--forecast" {
            let (Some(file), Some(out)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            let layers = args.map(PathBuf::from).collect::<Vec<_>>();
            if let Err(e) = sdmflow_desktop::project::forecast(
                file.as_ref(),
                &layers,
                out.as_ref(),
                &Default::default(),
            ) {
                eprintln!("{e}");
                std::process::exit(1)
            }
            return;
        }
        if flag == "--prepare" {
            let (Some(file), Some(out)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            let result = sdmflow_desktop::project::Project::load_for_preparation(file.as_ref())
                .and_then(|p| {
                    sdmflow_desktop::project::prepare(&p, out.as_ref(), &Default::default())
                });
            if let Err(e) = result {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
        if flag == "--project" {
            let (Some(file), Some(out)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            let project = sdmflow_desktop::project::Project::load(file.as_ref());
            if let Err(e) =
                project.and_then(|v| sdmflow_desktop::project::execute(&v, out.as_ref()))
            {
                eprintln!("{e}");
                std::process::exit(1)
            }
            return;
        }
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
    mod maps;
    mod protocol;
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

    use sdmflow_desktop::project::{Progress, Project};
    use std::path::Path;
    struct LocateRequest {
        path: PathBuf,
        reply: std::sync::mpsc::Sender<Vec<PathBuf>>,
    }
    #[derive(Default)]
    struct Screen {
        locate: Option<std::sync::mpsc::Receiver<LocateRequest>>,
        form: Project,
        advanced: bool,
        learning: bool,
        assembly: bool,
        reporting: bool,
        method: bool,
        sampling: bool,
        imported: Option<std::sync::mpsc::Receiver<Project>>,
        loading_field: bool,
        atlas: Option<maps::Browser>,
        output: Option<PathBuf>,
        result: Option<Summary>,
        task: Option<JoinHandle<Result<Summary, String>>>,
        progress: Progress,
        status: String,
    }
    thread_local! {static APP: RefCell<Screen>=RefCell::new(Screen::default());}
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    const ALIGN: &[(&str, &str)] = &[
        ("strict", "严格对齐"),
        ("nearest", "最邻近重采样"),
        ("bilinear", "双线性重采样"),
    ];
    const BALANCE: &[(&str, &str)] = &[
        ("presences", "出现或高响应样本"),
        ("absence", "缺失或低响应样本"),
        ("all", "所有样本"),
    ];
    const ORDINAL: &[(&str, &str)] = &[("cumulative", "累积概率"), ("link", "参考链接值取整")];
    const WORKERS: &[(&str, &str)] = &[
        ("1", "1（串行）"),
        ("2", "2"),
        ("3", "3"),
        ("4", "4"),
        ("5", "5"),
        ("6", "6"),
        ("7", "7"),
        ("8", "8"),
    ];
    const DNN_RECIPE: &[(&str, &str)] = &[
        ("inherit", "跟随原参数或全局预设"),
        ("cito_default", "cito 默认 · SGD 0.01"),
        ("cito_lower", "cito 降低学习率 · SGD 0.001"),
        ("selu_sgd", "SELU + SGD，手动参数"),
        ("selu_adam", "SELU + Adam，手动参数"),
        ("tanh_sgd", "tanh + SGD，手动参数"),
    ];
    const LOSSES: &[(&str, &str)] = &[("scaled", "缩放后拟合"), ("mse", "均方误差")];
    const SOURCES: &[(&str, &str)] = &[
        ("full", "全数据模型"),
        ("folds", "各验证折模型"),
        ("both", "全部拟合"),
    ];
    fn metric_options(response: &str, selection: bool) -> Vec<(&'static str, &'static str)> {
        let mut options = vec![("auto", "随响应类型")];
        for item in sdmflow_engine::analysis::metrics(response).unwrap_or_default() {
            if item.key != "MPA" {
                options.push((item.key, item.title));
            }
        }
        if selection {
            options.push(("user", "自定义分数"));
        }
        options
    }
    unsafe fn sync_scores(
        hwnd: HWND,
        response: &str,
        selection: Option<&str>,
        tuning: Option<&str>,
    ) {
        for (id, wanted) in [(90, tuning), (96, selection)] {
            let choices = metric_options(response, id == 96);
            let ctrl = GetDlgItem(hwnd, id);
            SendMessageW(ctrl, CB_RESETCONTENT, 0, 0);
            for (key, title) in &choices {
                let label = if matches!(*key, "user" | "auto") {
                    title.to_string()
                } else {
                    format!("{key} · {title}")
                };
                SendMessageW(ctrl, CB_ADDSTRING, 0, wide(&label).as_ptr() as isize);
            }
            let selected = choices
                .iter()
                .position(|(code, _)| *code == wanted.unwrap_or("auto"))
                .unwrap_or(0);
            SendMessageW(ctrl, CB_SETCURSEL, selected, 0);
            SendMessageW(ctrl, CB_SETDROPPEDWIDTH, 345, 0);
        }
    }
    const SUBSETS: &[(&str, &str)] = &[
        ("auto", "优先验证集"),
        ("calibration", "校准集"),
        ("validation", "验证折"),
        ("evaluation", "外部评估集"),
    ];
    const MODELS: &[&str] = &[
        "GLM", "SRE", "CTA", "RF", "RFd", "GBM", "XGBOOST", "GAM", "MARS", "FDA", "ANN", "DNN",
        "MAXNET", "MAXENT",
    ];
    const RESPONSE: &[(&str, &str)] = &[
        ("presence", "出现点与背景"),
        ("binary", "实测有无"),
        ("count", "计数"),
        ("relative", "相对丰度"),
        ("abundance", "丰度"),
        ("multiclass", "多分类"),
        ("ordinal", "有序分类"),
    ];
    const CV: &[(&str, &str)] = &[
        ("kfold", "随机 K 折"),
        ("random", "随机留出"),
        ("block", "空间四分块"),
        ("strat_x", "按经度分层"),
        ("strat_y", "按纬度分层"),
        ("user", "CSV 折表"),
        ("calibration", "训练掩码矩阵"),
        ("strat_both", "经纬双向分层"),
        ("env_all", "逐变量环境分层"),
        ("env:1", "第一变量分层"),
        ("biomod_kfold", "参考 K 折"),
        ("biomod_random", "参考随机留出"),
        ("biomod_sample", "二元向量抽样"),
    ];
    const WEIGHT: &[(&str, &str)] = &[
        ("balanced", "类别平衡"),
        ("uniform", "等权"),
        ("user", "CSV 权重"),
    ];
    const FORMULA: &[(&str, &str)] = &[
        ("simple", "一次"),
        ("quadratic", "二次"),
        ("polynomial", "三次多项式"),
        ("s_smoother", "平滑项"),
    ];
    const FIXED: &[(&str, &str)] = &[
        ("mean", "均值"),
        ("median", "中位数"),
        ("min", "最小值"),
        ("max", "最大值"),
    ];
    const PA: &[(&str, &str)] = &[
        ("random", "随机"),
        ("disk", "距离范围"),
        ("sre", "包络之外"),
        ("user", "CSV 掩码"),
    ];
    const GROUP: &[(&str, &str)] = &[
        ("PA+run", "逐次集成"),
        ("PA", "按背景组集成"),
        ("PA+algo", "背景与算法分组"),
        ("algo", "按算法集成"),
        ("all", "所有重复合并"),
    ];
    const ENS: &[(&str, &str)] = &[
        ("EMmean", "算术均值"),
        ("EMwmean", "按指标加权"),
        ("EMmedian", "中位数"),
        ("EMca", "投票比例"),
        ("EMmode", "类别众数"),
        ("EMfreq", "众数频率"),
    ];

    unsafe fn choose(hwnd: HWND, id: usize) -> Vec<PathBuf> {
        choose_named(hwnd, id, None)
    }
    unsafe fn choose_named(hwnd: HWND, id: usize, original: Option<&Path>) -> Vec<PathBuf> {
        let mut buf = vec![0u16; 65536];
        let multi = matches!(id, 2 | 8 | 140);
        let (pattern, caption) = match id {
            110 => (
                "Sdmflow\0layers.json;project.json;runs.json;assembly.json\0",
                "选择已有结果目录中的项目或图层索引",
            ),
            102 => (
                "Sdmflow\0catalog.json;runs.json\0",
                "选择已保存的模型目录或批次索引",
            ),
            48 => ("Sdmflow\0models.json\0", "选择已保存的 models.json"),
            51 => ("CSV\0*.csv\0", "独立验证表，不得与训练像元重叠"),
            1 => ("CSV\0*.csv\0", "选择单一物种的记录表"),
            4 => ("Sdmflow\0*.json\0", "打开已保存的工程"),
            5 => ("Sdmflow\0*.json\0", "保存到新的工程文件"),
            140 => (
                "原始输入\0*.csv;*.tif;*.tiff\0所有文件\0*.*\0",
                "重新定位文件",
            ),
            139 => ("GeoTIFF\0*.tif;*.tiff\0", "按顺序逐张添加分类抽样优先掩膜"),
            137 => ("GeoTIFF\0*.tif;*.tiff\0", "选择 EPSG:4326 输出网格模板"),
            6 => ("GeoTIFF\0*.tif;*.tiff\0", "正值区域将纳入分析"),
            8 => (
                "GeoTIFF\0*.tif;*.tiff\0CSV\0*.csv\0",
                "选择同一情景的环境层，变量名与当前一致",
            ),
            _ => (
                "GeoTIFF\0*.tif;*.tiff\0CSV\0*.csv\0",
                "选择对齐的环境层，按住 Ctrl 多选",
            ),
        };
        let filter = wide(pattern);
        let title = if let Some(file) = original {
            wide(&format!(
                "选择 {} 的原始副本，可多选同目录文件  |  {}",
                file.file_name().unwrap_or_default().to_string_lossy(),
                file.display()
            ))
        } else {
            wide(caption)
        };
        let extension = wide("json");
        let mut q = OPENFILENAMEW::default();
        q.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        q.hwndOwner = hwnd;
        q.lpstrFilter = filter.as_ptr();
        q.lpstrTitle = title.as_ptr();
        q.lpstrFile = buf.as_mut_ptr();
        q.nMaxFile = buf.len() as u32;
        q.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | if multi { OFN_ALLOWMULTISELECT } else { 0 };
        let ok = if id == 5 {
            q.lpstrDefExt = extension.as_ptr();
            GetSaveFileNameW(&mut q)
        } else {
            q.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut q)
        };
        if ok == 0 {
            return Vec::new();
        }
        let mut parts = buf
            .split(|v| *v == 0)
            .take_while(|s| !s.is_empty())
            .map(|s| PathBuf::from(OsString::from_wide(s)));
        let Some(parent) = parts.next() else {
            return Vec::new();
        };
        let mut files = parts.map(|s| parent.join(s)).collect::<Vec<_>>();
        if files.is_empty() {
            vec![parent]
        } else {
            files.sort();
            files
        }
    }
    unsafe fn set_form(hwnd: HWND, p: &Project) {
        APP.with(|a| a.borrow_mut().form.odmap = p.odmap.clone());
        sync_scores(
            hwnd,
            &p.response,
            p.selection_metric.as_deref(),
            p.tuning_metric.as_deref(),
        );
        for (id, opts, v) in [
            (123, ORDINAL, p.parameters.ordinal_method.as_str()),
            (113, LOSSES, p.parameters.regression_loss.as_str()),
            (142, DNN_RECIPE, p.dnn_recipe.as_str()),
            (95, SOURCES, p.member_source.as_str()),
            (97, SUBSETS, p.selection_dataset.as_str()),
            (93, ALIGN, p.alignment.as_str()),
            (89, BALANCE, p.balance.as_str()),
            (11, RESPONSE, p.response.as_str()),
            (12, CV, &p.cv),
            (14, WEIGHT, &p.weights),
            (15, PA, &p.pseudo_absence),
            (55, FORMULA, &p.formula),
            (57, FIXED, &p.curve_fixed),
            (17, ENS, &p.ensemble),
            (53, GROUP, &p.em_by),
        ] {
            let selected = opts.iter().position(|s| s.0 == v).unwrap_or(usize::MAX);
            SendMessageW(GetDlgItem(hwnd, id), CB_SETCURSEL, selected, 0);
        }
        SendMessageW(
            GetDlgItem(hwnd, 143),
            CB_SETCURSEL,
            p.workers.saturating_sub(1),
            0,
        );
        for (id, value) in [
            (
                98,
                p.score_threshold.map(|x| x.to_string()).unwrap_or_default(),
            ),
            (
                99,
                p.weight_decay.map(|x| x.to_string()).unwrap_or_default(),
            ),
            (100, p.chosen_members.join(", ")),
            (
                101,
                if p.user_scores.is_empty() {
                    String::new()
                } else {
                    serde_json::to_string(&p.user_scores).unwrap_or_default()
                },
            ),
            (124, p.prevalence.map(|v| v.to_string()).unwrap_or_default()),
            (112, p.tree.cta_xval.to_string()),
            (
                129,
                p.background_sizes
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            (130, p.aggregation.to_string()),
            (
                131,
                if p.priority_masks.is_empty() {
                    p.factor_priority.join(", ")
                } else {
                    format!(
                        "栅格|{}",
                        p.priority_masks
                            .iter()
                            .map(|path| path.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("|")
                    )
                },
            ),
            (
                135,
                if p.models_pa.is_empty() {
                    String::new()
                } else {
                    serde_json::to_string(&p.models_pa).unwrap_or_default()
                },
            ),
            (132, p.pa_seed.map(|v| v.to_string()).unwrap_or_default()),
            (114, p.curve_points.to_string()),
            (115, p.surface_points.to_string()),
            (44, p.pa_repetitions.to_string()),
            (45, p.cv_repetitions.to_string()),
            (46, p.training_fraction.to_string()),
            (13, p.folds.to_string()),
            (16, p.background.to_string()),
            (18, p.cutoff.to_string()),
            (19, p.seed.to_string()),
            (20, p.ridge.to_string()),
            (21, p.sre_quantile.to_string()),
            (22, p.min_km.to_string()),
            (23, p.max_km.map(|x| x.to_string()).unwrap_or_default()),
            (25, p.thin_km.to_string()),
            (26, p.tree.trees.to_string()),
            (27, p.tree.depth.to_string()),
            (28, p.importance_reps.to_string()),
            (29, p.min_auc.map(|x| x.to_string()).unwrap_or_default()),
            (56, p.interactions.to_string()),
            (59, p.categorical.join(",")),
            (60, p.tree.mtry.map(|v| v.to_string()).unwrap_or_default()),
            (61, p.tree.min_leaf.to_string()),
            (62, p.tree.cta_cp.to_string()),
            (63, p.tree.cta_depth.to_string()),
            (64, p.tree.cta_min_split.to_string()),
            (65, p.tree.cta_min_leaf.to_string()),
            (66, p.tree.gbm_depth.to_string()),
            (67, p.tree.gbm_min_leaf.to_string()),
            (68, p.tree.gbm_subsample.to_string()),
            (69, p.tree.gbm_shrinkage.to_string()),
            (70, p.tree.subsample.to_string()),
            (71, p.tree.shrinkage.to_string()),
            (72, p.tree.gamma.to_string()),
            (73, p.tree.lambda.to_string()),
            (74, p.alpha.to_string()),
            (77, p.parameters.smoothing.to_string()),
            (78, p.parameters.mars_penalty.to_string()),
            (79, p.parameters.fda_penalty.to_string()),
            (80, p.parameters.maxnet_penalty.to_string()),
            (81, p.parameters.maxent_penalty.to_string()),
            (82, p.parameters.maxent_iterations.to_string()),
            (83, p.parameters.ann_units.to_string()),
            (
                84,
                p.parameters
                    .dnn_layers
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            (85, p.parameters.learning_rate.to_string()),
            (86, p.parameters.decay.to_string()),
            (87, p.parameters.batch.to_string()),
            (
                88,
                p.parameters
                    .epochs
                    .map(|x| x.to_string())
                    .unwrap_or_default(),
            ),
            (
                91,
                if p.grid.is_empty() {
                    String::new()
                } else {
                    serde_json::to_string(&p.grid).unwrap_or_default()
                },
            ),
        ] {
            SetWindowTextW(GetDlgItem(hwnd, id), wide(&value).as_ptr());
        }
        SendMessageW(
            GetDlgItem(hwnd, 75),
            BM_SETCHECK,
            p.auto_threshold as usize,
            0,
        );
        SendMessageW(
            GetDlgItem(hwnd, 141),
            BM_SETCHECK,
            p.bigboss_options as usize,
            0,
        );
        SendMessageW(
            GetDlgItem(hwnd, 122),
            BM_SETCHECK,
            p.reference_options as usize,
            0,
        );
        SendMessageW(
            GetDlgItem(hwnd, 125),
            BM_SETCHECK,
            p.scale_models as usize,
            0,
        );
        SendMessageW(
            GetDlgItem(hwnd, 128),
            BM_SETCHECK,
            p.reference_sampling as usize,
            0,
        );
        SendMessageW(GetDlgItem(hwnd, 58), BM_SETCHECK, p.bivariate as usize, 0);
        SendMessageW(GetDlgItem(hwnd, 47), BM_SETCHECK, p.tune as usize, 0);
        SendMessageW(GetDlgItem(hwnd, 24), BM_SETCHECK, p.deduplicate as usize, 0);
        for (i, &name) in MODELS.iter().enumerate() {
            SendMessageW(
                GetDlgItem(hwnd, 30 + i as i32),
                BM_SETCHECK,
                p.models.iter().any(|v| v == name) as usize,
                0,
            );
        }
    }
    unsafe fn read_form(hwnd: HWND) -> Result<Project, String> {
        let mut p = APP.with(|a| a.borrow().form.clone());
        let text = |id| {
            let mut buf = vec![
                0u16;
                (GetWindowTextLengthW(GetDlgItem(hwnd, id)).clamp(0, 65534) + 1)
                    as usize
            ];
            let n = GetWindowTextW(GetDlgItem(hwnd, id), buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..n.max(0) as usize])
                .trim()
                .to_string()
        };
        let param = |id, options: &[(&str, &str)]| -> Result<String, String> {
            let k = SendMessageW(GetDlgItem(hwnd, id), CB_GETCURSEL, 0, 0);
            options
                .get(k as usize)
                .map(|v| v.0.to_string())
                .ok_or_else(|| "请检查选项".to_string())
        };
        p.response = param(11, RESPONSE)?;
        p.cv = param(12, CV)?;
        p.weights = param(14, WEIGHT)?;
        p.pseudo_absence = param(15, PA)?;
        p.ensemble = param(17, ENS)?;
        p.em_by = param(53, GROUP)?;
        let err = "参数含无效数字，请检查折数、阈值和采样设置";
        p.tree.cta_xval = text(112).parse().map_err(|_| err)?;
        p.parameters.ordinal_method = param(123, ORDINAL)?;
        p.prevalence = if text(124).is_empty() {
            None
        } else {
            Some(
                text(124)
                    .parse()
                    .map_err(|_| "目标出现比例应为 0 到 1 之间的数值")?,
            )
        };
        p.bigboss_options = SendMessageW(GetDlgItem(hwnd, 141), BM_GETCHECK, 0, 0) == 1;
        p.reference_options = SendMessageW(GetDlgItem(hwnd, 122), BM_GETCHECK, 0, 0) == 1;
        p.scale_models = SendMessageW(GetDlgItem(hwnd, 125), BM_GETCHECK, 0, 0) == 1;
        p.parameters.regression_loss = param(113, LOSSES)?;
        p.dnn_recipe = param(142, DNN_RECIPE)?;
        p.workers = param(143, WORKERS)?.parse().map_err(|_| err)?;
        p.reference_sampling = SendMessageW(GetDlgItem(hwnd, 128), BM_GETCHECK, 0, 0) == 1;
        p.aggregation = text(130).parse().map_err(|_| "聚合倍数需为正整数")?;
        p.pa_seed = if text(132).is_empty() {
            None
        } else {
            Some(text(132).parse().map_err(|_| "背景随机种子需为正整数")?)
        };
        p.background_sizes = if text(129).is_empty() {
            vec![]
        } else {
            text(129)
                .split([',', '，'])
                .map(|s| {
                    s.trim()
                        .parse::<usize>()
                        .map_err(|_| "各组数量需要逗号分隔的正整数".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        p.models_pa = if text(135).is_empty() {
            Default::default()
        } else {
            serde_json::from_str(&text(135)).map_err(|_| "算法与背景组需使用 JSON 格式")?
        };
        let priorities = text(131);
        p.priority_masks.clear();
        p.factor_priority.clear();
        if let Some(list) = priorities.trim().strip_prefix("栅格|") {
            for item in list.split('|').map(str::trim) {
                if item.is_empty() {
                    return Err("优先掩膜路径不能为空".into());
                }
                p.priority_masks.push(PathBuf::from(item));
            }
        } else {
            p.factor_priority = priorities
                .split([',', '，'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
        }
        p.curve_points = text(114).parse().map_err(|_| err)?;
        p.surface_points = text(115).parse().map_err(|_| err)?;
        p.member_source = param(95, SOURCES)?;
        p.selection_dataset = param(97, SUBSETS)?;
        let score = param(96, &metric_options(&p.response, true))?;
        p.selection_metric = (score != "auto").then_some(score);
        p.score_threshold = if text(98).is_empty() {
            None
        } else {
            Some(text(98).parse().map_err(|_| err)?)
        };
        p.weight_decay = if text(99).is_empty() {
            None
        } else {
            Some(text(99).parse().map_err(|_| err)?)
        };
        p.chosen_members = text(100)
            .split([',', '，', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        p.user_scores = if text(101).is_empty() {
            Default::default()
        } else {
            serde_json::from_str(&text(101)).map_err(|e| format!("自定义分数格式错误 {e}"))?
        };
        p.folds = text(13).parse().map_err(|_| err)?;
        p.background = text(16).parse().map_err(|_| err)?;
        p.cutoff = text(18).parse().map_err(|_| err)?;
        p.seed = text(19).parse().map_err(|_| err)?;
        p.ridge = text(20).parse().map_err(|_| err)?;
        p.sre_quantile = text(21).parse().map_err(|_| err)?;
        p.min_km = text(22).parse().map_err(|_| err)?;
        p.max_km = if text(23).is_empty() {
            None
        } else {
            Some(text(23).parse().map_err(|_| err)?)
        };
        p.deduplicate = SendMessageW(GetDlgItem(hwnd, 24), BM_GETCHECK, 0, 0) == 1;
        p.pa_repetitions = text(44).parse().map_err(|_| err)?;
        p.cv_repetitions = text(45).parse().map_err(|_| err)?;
        p.training_fraction = text(46).parse().map_err(|_| err)?;
        p.tune = SendMessageW(GetDlgItem(hwnd, 47), BM_GETCHECK, 0, 0) == 1;
        p.thin_km = text(25).parse().map_err(|_| err)?;
        p.tree.trees = text(26).parse().map_err(|_| err)?;
        p.tree.depth = text(27).parse().map_err(|_| err)?;
        p.importance_reps = text(28).parse().map_err(|_| err)?;
        p.min_auc = if text(29).is_empty() {
            None
        } else {
            Some(text(29).parse().map_err(|_| err)?)
        };
        p.formula = param(55, FORMULA)?;
        p.curve_fixed = param(57, FIXED)?;
        p.interactions = text(56).parse().map_err(|_| err)?;
        p.auto_threshold = SendMessageW(GetDlgItem(hwnd, 75), BM_GETCHECK, 0, 0) == 1;
        p.bivariate = SendMessageW(GetDlgItem(hwnd, 58), BM_GETCHECK, 0, 0) == 1;
        p.categorical = text(59)
            .split([',', '，'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        p.tree.mtry = if text(60).is_empty() {
            None
        } else {
            Some(text(60).parse().map_err(|_| err)?)
        };
        p.tree.min_leaf = text(61).parse().map_err(|_| err)?;
        p.tree.cta_cp = text(62).parse().map_err(|_| err)?;
        p.tree.cta_depth = text(63).parse().map_err(|_| err)?;
        p.tree.cta_min_split = text(64).parse().map_err(|_| err)?;
        p.tree.cta_min_leaf = text(65).parse().map_err(|_| err)?;
        p.tree.gbm_depth = text(66).parse().map_err(|_| err)?;
        p.tree.gbm_min_leaf = text(67).parse().map_err(|_| err)?;
        p.tree.gbm_subsample = text(68).parse().map_err(|_| err)?;
        p.tree.gbm_shrinkage = text(69).parse().map_err(|_| err)?;
        p.tree.subsample = text(70).parse().map_err(|_| err)?;
        p.tree.shrinkage = text(71).parse().map_err(|_| err)?;
        p.tree.gamma = text(72).parse().map_err(|_| err)?;
        p.tree.lambda = text(73).parse().map_err(|_| err)?;
        p.alpha = text(74).parse().map_err(|_| err)?;
        p.parameters.smoothing = text(77).parse().map_err(|_| err)?;
        p.parameters.mars_penalty = text(78).parse().map_err(|_| err)?;
        p.parameters.fda_penalty = text(79).parse().map_err(|_| err)?;
        p.parameters.maxnet_penalty = text(80).parse().map_err(|_| err)?;
        p.parameters.maxent_penalty = text(81).parse().map_err(|_| err)?;
        p.parameters.maxent_iterations = text(82).parse().map_err(|_| err)?;
        p.parameters.ann_units = text(83).parse().map_err(|_| err)?;
        p.parameters.dnn_layers = text(84)
            .split([',', '，'])
            .map(|n| n.trim().parse::<usize>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| err)?;
        p.parameters.learning_rate = text(85).parse().map_err(|_| err)?;
        p.parameters.decay = text(86).parse().map_err(|_| err)?;
        p.parameters.batch = text(87).parse().map_err(|_| err)?;
        p.parameters.epochs = if text(88).is_empty() {
            None
        } else {
            Some(text(88).parse().map_err(|_| err)?)
        };
        p.alignment = param(93, ALIGN)?;
        p.balance = param(89, BALANCE)?;
        let tune_key = param(90, &metric_options(&p.response, false))?;
        p.tuning_metric = (tune_key != "auto").then_some(tune_key);
        p.grid = if text(91).is_empty() {
            Default::default()
        } else {
            serde_json::from_str(&text(91)).map_err(|e| format!("候选网格格式错误 {e}"))?
        };
        p.parameters.validate()?;
        p.models = MODELS
            .iter()
            .enumerate()
            .filter_map(|(i, name)| {
                (SendMessageW(GetDlgItem(hwnd, 30 + i as i32), BM_GETCHECK, 0, 0) == 1)
                    .then(|| name.to_string())
            })
            .collect();
        Ok(p)
    }
    unsafe fn controls(hwnd: HWND, font: HFONT, module: HINSTANCE) {
        let control =
            |id: usize, kind: &str, caption: &str, x: i32, y: i32, w: i32, h: i32, style: u32| {
                let c = CreateWindowExW(
                    if kind == "EDIT" { WS_EX_CLIENTEDGE } else { 0 },
                    wide(kind).as_ptr(),
                    wide(caption).as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                    x,
                    y,
                    w,
                    h,
                    hwnd,
                    id as HMENU,
                    module,
                    null(),
                );
                SendMessageW(c, WM_SETFONT, font as usize, 1);
                c
            };
        for (id, x, y, w, label) in [
            (104, 751, 86, 91, "看地图"),
            (110, 853, 86, 106, "打开地图"),
            (106, 567, 82, 64, "放大"),
            (107, 638, 82, 64, "缩小"),
            (108, 711, 82, 75, "复位"),
            (109, 856, 17, 104, "返回工程"),
            (111, 796, 82, 162, "下一图层"),
            (54, 124, 17, 64, "高级"),
            (1, 28, 119, 123, "记录 CSV"),
            (2, 160, 119, 136, "当前环境层"),
            (3, 756, 601, 205, "开始建模 / 续跑"),
            (51, 195, 17, 134, "独立验证 CSV"),
            (52, 339, 17, 67, "清除"),
            (48, 417, 17, 126, "加载模型投影"),
            (49, 554, 17, 126, "结果目录"),
            (50, 751, 558, 210, "查看报告与图表"),
            (127, 558, 558, 182, "采样与数据核查"),
            (4, 694, 17, 124, "打开工程"),
            (5, 830, 17, 127, "另存工程"),
            (6, 305, 119, 124, "研究区掩膜"),
            (7, 438, 119, 83, "清除"),
            (8, 28, 170, 145, "添加投影情景"),
            (9, 181, 170, 115, "清空情景"),
            (10, 602, 601, 130, "取消任务"),
        ] {
            control(id, "BUTTON", label, x, y, w, 34, 0);
        }
        for (id, x, y, w, opts) in [
            (123, 44, 430, 241, ORDINAL),
            (142, 610, 302, 328, DNN_RECIPE),
            (143, 757, 156, 181, WORKERS),
            (113, 522, 401, 198, LOSSES),
            (95, 42, 164, 202, SOURCES),
            (96, 273, 164, 205, &[]),
            (97, 505, 164, 204, SUBSETS),
            (93, 522, 474, 198, ALIGN),
            (89, 43, 474, 199, BALANCE),
            (90, 274, 474, 208, &[]),
            (55, 43, 162, 196, FORMULA),
            (57, 522, 162, 198, FIXED),
            (11, 28, 265, 147, RESPONSE),
            (12, 184, 265, 154, CV),
            (14, 414, 265, 107, WEIGHT),
            (15, 28, 327, 126, PA),
            (17, 28, 531, 126, ENS),
            (53, 553, 564, 182, GROUP),
        ] {
            let ctrl = control(
                id,
                "COMBOBOX",
                "",
                x,
                y,
                w,
                250,
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
            );
            for option in opts {
                SendMessageW(ctrl, CB_ADDSTRING, 0, wide(option.1).as_ptr() as isize);
            }
        }
        for (id, x, y, w) in [
            (124, 44, 302, 241),
            (112, 754, 163, 191),
            (114, 754, 234, 191),
            (115, 754, 401, 191),
            (98, 742, 164, 196),
            (99, 42, 243, 196),
            (100, 42, 327, 893),
            (101, 42, 406, 893),
            (44, 28, 587, 95),
            (45, 141, 587, 95),
            (46, 254, 587, 91),
            (56, 274, 162, 208),
            (59, 43, 229, 905),
            (60, 43, 471, 196),
            (61, 274, 471, 208),
            (62, 43, 327, 196),
            (63, 274, 327, 208),
            (64, 522, 327, 198),
            (65, 754, 327, 191),
            (66, 43, 399, 196),
            (67, 274, 399, 208),
            (68, 522, 399, 198),
            (69, 754, 399, 191),
            (70, 522, 471, 198),
            (71, 754, 471, 191),
            (72, 43, 541, 196),
            (73, 274, 541, 208),
            (74, 522, 541, 198),
            (77, 43, 163, 196),
            (78, 274, 163, 208),
            (79, 522, 163, 198),
            (80, 43, 234, 196),
            (81, 274, 234, 208),
            (82, 522, 234, 198),
            (83, 43, 333, 196),
            (84, 274, 333, 208),
            (85, 522, 333, 198),
            (86, 754, 333, 191),
            (87, 43, 401, 196),
            (88, 274, 401, 208),
            (91, 43, 551, 905),
            (13, 347, 265, 58),
            (16, 163, 327, 90),
            (22, 263, 327, 78),
            (23, 350, 327, 78),
            (25, 437, 327, 84),
            (19, 28, 388, 84),
            (20, 121, 388, 75),
            (21, 205, 388, 81),
            (26, 295, 388, 70),
            (27, 374, 388, 65),
            (28, 448, 388, 73),
            (18, 165, 531, 84),
            (29, 261, 531, 86),
        ] {
            let c = control(id, "EDIT", "", x, y, w, 28, ES_AUTOHSCROLL as u32);
            SendMessageW(c, windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT, 48, 0);
        }
        control(
            47,
            "BUTTON",
            "内层调参",
            363,
            587,
            149,
            28,
            BS_AUTOCHECKBOX as u32,
        );
        control(
            24,
            "BUTTON",
            "同像元去重",
            363,
            531,
            148,
            28,
            BS_AUTOCHECKBOX as u32,
        );
        for (i, &algo) in MODELS.iter().enumerate() {
            let x = [28, 95, 163, 224, 283, 342, 426][i % 7];
            control(
                30 + i,
                "BUTTON",
                algo,
                x,
                if i < 7 { 450 } else { 477 },
                if i % 7 == 6 {
                    96
                } else if i % 7 == 5 {
                    83
                } else if i % 7 == 4 {
                    57
                } else {
                    63
                },
                24,
                BS_AUTOCHECKBOX as u32,
            );
        }
        control(
            75,
            "BUTTON",
            "训练折选择 TSS 阈值",
            754,
            539,
            209,
            30,
            BS_AUTOCHECKBOX as u32,
        );
        control(
            58,
            "BUTTON",
            "双变量响应",
            754,
            162,
            192,
            28,
            BS_AUTOCHECKBOX as u32,
        );
        SendMessageW(
            GetDlgItem(hwnd, 59),
            windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
            1024,
            0,
        );
        control(76, "BUTTON", "其他模型与调参", 748, 92, 195, 33, 0);
        control(92, "BUTTON", "重置模型参数", 750, 466, 194, 34, 0);
        SendMessageW(
            GetDlgItem(hwnd, 91),
            windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
            1024,
            0,
        );
        control(94, "BUTTON", "集成成员与筛选", 548, 92, 186, 33, 0);
        control(102, "BUTTON", "从已有结果重组并投影", 42, 518, 276, 40, 0);
        control(103, "BUTTON", "清空筛选条件", 342, 518, 180, 40, 0);
        for id in [100, 101] {
            SendMessageW(
                GetDlgItem(hwnd, id),
                windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
                65534,
                0,
            );
        }
        control(
            105,
            "COMBOBOX",
            "",
            22,
            85,
            528,
            435,
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        );
        for id in [105, 106, 107, 108, 109, 111] {
            ShowWindow(GetDlgItem(hwnd, id), SW_HIDE);
        }
        for id in 55..=103 {
            ShowWindow(GetDlgItem(hwnd, id), SW_HIDE);
        }
        control(144, "BUTTON", "指标说明", 537, 518, 188, 40, 0);
        control(116, "BUTTON", "ODMAP 研究信息", 747, 518, 189, 40, 0);
        let selector = control(
            117,
            "COMBOBOX",
            "",
            42,
            208,
            585,
            420,
            CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        );
        for &(key, title) in protocol::FIELDS {
            SendMessageW(
                selector,
                CB_ADDSTRING,
                0,
                wide(&format!("{key:02}   {title}")).as_ptr() as isize,
            );
        }
        SendMessageW(selector, CB_SETCURSEL, 0, 0);
        let edit = control(
            118,
            "EDIT",
            "",
            42,
            301,
            886,
            194,
            WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
        );
        SendMessageW(
            edit,
            windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
            8192,
            0,
        );
        control(119, "BUTTON", "上一项", 657, 205, 129, 34, 0);
        control(120, "BUTTON", "下一项", 798, 205, 129, 34, 0);
        control(121, "BUTTON", "参数预设与校准", 351, 92, 184, 33, 0);
        control(
            122,
            "BUTTON",
            "按算法应用参考参数",
            44,
            154,
            258,
            35,
            BS_AUTOCHECKBOX as u32,
        );
        control(
            125,
            "BUTTON",
            "二元模型预测校准",
            360,
            300,
            246,
            35,
            BS_AUTOCHECKBOX as u32,
        );
        control(
            141,
            "BUTTON",
            "Bigboss（未设置）",
            330,
            154,
            351,
            35,
            BS_AUTOCHECKBOX as u32,
        );
        control(126, "BUTTON", "恢复本页默认值", 44, 534, 220, 40, 0);
        control(
            128,
            "BUTTON",
            "使用参考抽样规则",
            44,
            155,
            303,
            33,
            BS_AUTOCHECKBOX as u32,
        );
        for (id, x, y, w) in [
            (129, 44, 264, 466),
            (130, 550, 264, 162),
            (132, 748, 264, 188),
            (131, 44, 369, 695),
            (135, 44, 462, 891),
        ] {
            let c = control(id, "EDIT", "", x, y, w, 29, ES_AUTOHSCROLL as u32);
            SendMessageW(
                c,
                windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
                if id == 131 { 65534 } else { 2048 },
                0,
            );
        }
        control(139, "BUTTON", "追加优先掩膜", 750, 368, 185, 31, 0);
        control(133, "BUTTON", "仅核查并导出分折", 44, 515, 247, 42, 0);
        control(136, "BUTTON", "导出可迁移工程", 536, 515, 188, 42, 0);
        control(140, "BUTTON", "重新定位原始文件", 739, 515, 195, 42, 0);
        control(134, "BUTTON", "重置采样参数", 309, 515, 202, 42, 0);
        control(137, "BUTTON", "选择输出网格模板", 44, 478, 179, 34, 0);
        control(138, "BUTTON", "清除", 232, 478, 67, 34, 0);
        for i in (112..=126).chain(128..=144) {
            ShowWindow(GetDlgItem(hwnd, i), SW_HIDE);
        }
        set_form(hwnd, &Project::default());
        update(hwnd)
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
        let ink = 0x3a2c1b;
        let teal = 0x6c5904;
        let gray = 0x766d60;
        panel(dc, 0, 0, 1100, 800, 0xf6f7f7);
        panel(dc, 0, 0, 1100, 68, 0x40331a);
        label(dc, 28, 15, 98, 46, 21, true, 0xffffff, "Sdmflow");
        if let Some(browser) = &s.atlas {
            browser.paint(dc);
            EndPaint(hwnd, &ps);
            return;
        }
        if s.sampling {
            panel(dc, 16, 81, 956, 541, 0xffffff);
            label(dc, 42, 95, 295, 30, 19, true, teal, "采样与数据核查");
            label(dc,354,145,586,66,14,false,gray,"表格候选点按行抽取。经纬度栅格按纬度加权。先在主页选择背景方法、重复次数、距离和交叉验证方式。");
            for (x, y, w, title) in [
                (44, 233, 469, "各组背景数量，留空时沿用主页设置"),
                (550, 233, 185, "聚合倍数"),
                (748, 233, 197, "独立背景随机种子"),
                (
                    44,
                    339,
                    846,
                    "分类水平采样优先顺序，输入逗号分隔的 CSV 列名，或逐张添加栅格掩膜",
                ),
            ] {
                label(dc, x, y, w, 24, 14, true, ink, title);
            }
            label(dc,44,301,879,40,14,false,gray,"示例  120, 80, 120。重复次数需设为 3。聚合 1 表示保持原栅格，按块聚合只适用于参考随机与距离抽样。");
            label(dc,44,400,886,24,14,false,gray,"从左到右优先覆盖稀有类别。栅格中 1 表示优先，0 或 NoData 留待后续抽样。清空上方输入框即可移除。");
            label(
                dc,
                44,
                430,
                886,
                26,
                14,
                false,
                ink,
                r#"指定算法使用的背景组，未列出的算法使用全部组。示例  {"GLM":[1,3],"SRE":[1,2]}"#,
            );
            label(
                dc,
                44,
                578,
                870,
                30,
                14,
                false,
                gray,
                "选择结果目录中的 project.json。重新定位仅接受内容一致的备份，生成新副本。分享前请检查数据和历史路径。",
            );
            EndPaint(hwnd, &ps);
            return;
        }
        if s.method {
            panel(dc, 16, 81, 956, 541, 0xffffff);
            label(dc, 42, 94, 290, 34, 20, true, teal, "参数预设与校准");
            label(dc, 757, 129, 183, 23, 14, true, ink, "并行训练任务上限");
            label(dc,44,200,888,66,15,false,gray,"默认使用手动参数。与 biomod2 对照时可勾选参考参数，结果仍可能有差异。Bigboss 仅供旧工程。固定 cito 方案跳过宽度搜索。并行数受可用处理器和预计内存限制，MAXENT 单独运行。");
            label(
                dc,
                44,
                269,
                290,
                25,
                15,
                true,
                ink,
                "平衡权重的目标出现比例",
            );
            label(
                dc,
                44,
                341,
                285,
                53,
                14,
                false,
                gray,
                "留空保持原设置。参考预设默认为 0.5。仅适用于二元平衡权重。",
            );
            label(
                dc,
                610,
                269,
                323,
                25,
                15,
                true,
                ink,
                "DNN 训练方式（优先于上方预设）",
            );
            label(dc,360,341,561,58,14,false,gray,"校准只用训练折，SRE 不校准。cito 使用两层各 50 个单元和 100 轮训练。若损失发散，可选择较低学习率。");
            label(dc, 44, 400, 305, 24, 15, true, ink, "有序分类 GLM 与 GAM");
            label(dc,360,421,554,82,14,false,gray,"累积概率模式拟合各等级分界。参考模式把最低等级与其他等级分开建模，再按链接值取整。开启参考预设会自动使用后者。");
            let template = s
                .form
                .template
                .as_deref()
                .and_then(Path::file_name)
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_else(|| {
                    "默认采用第一图层。可另选 WGS84 经纬度栅格，仅使用其网格。".into()
                });
            label(dc, 320, 483, 625, 42, 14, false, ink, &template);
            label(dc,306,528,601,63,14,false,gray,"启用调参后，可在报告中查看各折和全数据拟合实际采用的参数。DNN 训练方式可单独指定。");
            EndPaint(hwnd, &ps);
            return;
        }
        if s.reporting {
            protocol::paint_editor(dc, &s.form);
            EndPaint(hwnd, &ps);
            return;
        }
        if s.assembly {
            panel(dc, 16, 81, 956, 562, 0xffffff);
            label(dc, 42, 94, 498, 34, 20, true, teal, "按校准任务选择模型");
            for (x, y, name) in [
                (42, 136, "纳入哪些拟合"),
                (273, 136, "选择指标"),
                (505, 136, "评分来源"),
                (742, 136, "筛选阈值，可留空"),
                (42, 215, "权重倍数，空为按比例"),
            ] {
                label(dc, x, y, 210, 24, 14, false, gray, name);
            }
            label(dc,270,208,650,72,15,false,gray,"点击“指标说明”查看适用指标与目标值。误差类指标按最大值筛选，BIAS 填写允许偏离 1 的最大距离，其余分数按最低值筛选。");
            label(
                dc,
                42,
                295,
                903,
                28,
                15,
                false,
                ink,
                "成员编号，逗号分隔。留空选择全部。示例  PA1_RUN1_GLM, PA1_RUN3_SRE",
            );
            label(
                dc,
                42,
                378,
                903,
                28,
                15,
                false,
                ink,
                r#"自定义分数表，仅在选择对应指标时使用。示例  {"PA1_RUN1_GLM":0.8,"PA1_RUN3_SRE":0.6}"#,
            );
            label(dc,42,452,890,56,14,false,gray,"优先验证集会对全数据拟合使用校准分数。按参考规则，SRE 不参与二元加权均值。筛选后没有可用模型时保留失败原因。");
            label(dc,42,572,894,58,14,false,gray,"重组时先选择此前运行的 catalog.json 或 runs.json，再选择新的环境层或预测表。该操作只加载已有模型，不执行训练。");
            EndPaint(hwnd, &ps);
            return;
        }
        if s.learning {
            panel(dc, 16, 81, 956, 541, 0xffffff);
            label(dc, 42, 95, 665, 30, 19, true, teal, "平滑、样条和最大熵");
            label(dc, 42, 271, 800, 30, 19, true, teal, "神经网络");
            for (x, y, title) in [
                (754, 138, "CTA 内折数，0 关闭"),
                (754, 207, "单变量曲线点数"),
                (522, 375, "数值 DNN 损失"),
                (754, 375, "双变量每轴点数"),
                (43, 138, "GAM 平滑惩罚"),
                (274, 138, "MARS 剪枝惩罚"),
                (522, 138, "FDA 剪枝惩罚"),
                (43, 207, "MAXNET 正则乘数"),
                (274, 207, "MAXENT 正则乘数"),
                (522, 207, "MAXENT 最大迭代"),
                (43, 307, "ANN 隐层单元"),
                (274, 307, "DNN 隐层，以逗号分隔"),
                (522, 307, "学习率"),
                (754, 307, "权重衰减"),
                (43, 375, "批大小"),
                (274, 375, "轮数，留空自动"),
                (522, 448, "与第一图层对齐"),
                (43, 448, "分层依据"),
                (274, 448, "内层调参指标"),
            ] {
                label(dc, x, y, 213, 22, 14, false, gray, title)
            }
            label(
                dc,
                43,
                522,
                910,
                24,
                14,
                false,
                gray,
                r#"候选网格 JSON，留空使用默认值。示例  {"GLM":[0.1,1,10],"SRE":[0.01,0.025]}"#,
            );
            label(
                dc,
                43,
                590,
                885,
                23,
                14,
                false,
                ink,
                "投影输入请选最邻近或双线性。输出采用 WGS84 经纬度网格，分类变量和掩膜始终取最邻近。",
            );
            EndPaint(hwnd, &ps);
            return;
        }
        if s.advanced {
            panel(dc, 16, 81, 956, 541, 0xffffff);
            label(dc, 42, 95, 860, 30, 19, true, teal, "模型公式和响应曲线");
            label(
                dc,
                42,
                266,
                880,
                32,
                19,
                true,
                teal,
                "分类树、随机森林与提升树",
            );
            for (x, y, title) in [
                (43, 135, "GLM 公式"),
                (274, 135, "交互深度  0 至 2"),
                (522, 135, "曲线固定值"),
                (43, 203, "分类环境变量名，以逗号分隔。类别需编码为整数。"),
                (43, 300, "CTA 复杂度代价"),
                (274, 300, "CTA 最大深度"),
                (522, 300, "CTA 最小分裂数"),
                (754, 300, "CTA 叶节点下限"),
                (43, 373, "GBM 树深"),
                (274, 373, "GBM 叶节点下限"),
                (522, 373, "GBM 行抽样比例"),
                (754, 373, "GBM 学习率"),
                (43, 445, "候选变量数，空为自动"),
                (274, 445, "森林与二阶树叶节点下限"),
                (522, 445, "二阶树行抽样比例"),
                (754, 445, "二阶树学习率"),
                (43, 516, "二阶树分裂惩罚"),
                (274, 516, "二阶树正则惩罚"),
                (522, 516, "区间显著性水平"),
            ] {
                label(
                    dc,
                    x,
                    y,
                    if y == 203 { 875 } else { 213 },
                    24,
                    14,
                    false,
                    gray,
                    title,
                );
            }
            label(dc,42,584,888,24,14,false,ink,"点击顶部的“返回”继续，当前设置会随工程保存。内层调参启用时，候选项会覆盖相应参数。");
            EndPaint(hwnd, &ps);
            return;
        }
        panel(dc, 16, 81, 520, 544, 0xffffff);
        let eval = s
            .form
            .evaluation
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "未选择独立验证集".into());
        label(dc, 238, 90, 277, 24, 14, false, gray, &eval);
        panel(dc, 548, 81, 424, 490, 0xffffff);
        label(dc, 28, 89, 493, 26, 17, true, teal, "01    观测与环境");
        label(
            dc,
            304,
            174,
            218,
            26,
            14,
            false,
            ink,
            &format!(
                "{} 个变量   {} 个情景   掩膜{}",
                s.form.layers.len() + s.form.table_columns.len(),
                s.form.scenarios.len(),
                if s.form.mask.is_some() {
                    "已选"
                } else {
                    "未选"
                }
            ),
        );
        label(dc, 28, 211, 495, 25, 17, true, teal, "02    采样与交叉验证");
        for (x, y, w, name) in [
            (28, 564, 104, "背景重复"),
            (141, 564, 105, "验证重复"),
            (254, 564, 104, "留出训练比"),
            (28, 242, 130, "响应类型"),
            (184, 242, 135, "验证方案"),
            (347, 242, 60, "折数"),
            (414, 242, 105, "权重"),
            (28, 304, 120, "背景策略"),
            (163, 304, 93, "背景上限"),
            (263, 304, 84, "最小 km"),
            (350, 304, 84, "最大 km"),
            (437, 304, 83, "稀疏 km"),
            (28, 365, 90, "随机种子"),
            (121, 365, 80, "岭系数"),
            (205, 365, 83, "SRE 分位"),
            (295, 365, 70, "树数量"),
            (374, 365, 65, "树深"),
            (448, 365, 72, "置换次数"),
            (28, 510, 126, "集成方法"),
            (165, 510, 90, "二值阈值"),
            (261, 510, 90, "最低 AUC"),
        ] {
            label(dc, x, y, w, 22, 14, false, gray, name)
        }
        label(dc, 28, 426, 161, 26, 17, true, teal, "03    模型与集成");
        let source = if SendMessageW(GetDlgItem(hwnd, 141), BM_GETCHECK, 0, 0) == 1 {
            "Bigboss（旧工程）"
        } else if SendMessageW(GetDlgItem(hwnd, 122), BM_GETCHECK, 0, 0) == 1 {
            "参考参数"
        } else {
            "手动参数"
        };
        let choice = SendMessageW(GetDlgItem(hwnd, 142), CB_GETCURSEL, 0, 0);
        let extra = match choice {
            1 => " · DNN cito 0.01",
            2 => " · DNN cito 0.001",
            3..=5 => " · DNN 单独设置",
            _ => "",
        };
        label(
            dc,
            196,
            426,
            327,
            25,
            14,
            false,
            gray,
            &format!("参数来源  {source}{extra}"),
        );
        label(
            dc,
            564,
            90,
            390,
            29,
            17,
            true,
            teal,
            "当前环境    /    预测结果",
        );
        if let Some(r) = &s.result {
            let prepared = s
                .output
                .as_ref()
                .is_some_and(|path| path.join("preparation.json").is_file());
            if r.width == 0 || r.height == 0 {
                label(
                    dc,
                    579,
                    175,
                    355,
                    132,
                    18,
                    true,
                    teal,
                    if prepared {
                        "数据核查已完成。打开报告查看分折状态和样本明细。"
                    } else {
                        "结果已生成。请打开结果目录查看逐行预测或各组投影。"
                    },
                );
            } else {
                let mut bmp = BITMAPINFO::default();
                bmp.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                bmp.bmiHeader.biWidth = r.width as i32;
                bmp.bmiHeader.biHeight = -(r.height as i32);
                bmp.bmiHeader.biPlanes = 1;
                bmp.bmiHeader.biBitCount = 32;
                let scale = f64::min(386. / r.width as f64, 240. / r.height as f64);
                let w = ((r.width as f64 * scale) as i32).max(1);
                let h = ((r.height as f64 * scale) as i32).max(1);
                StretchDIBits(
                    dc,
                    760 - w / 2,
                    250 - h / 2,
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
                for i in 0..160 {
                    let tone = |a: f64, b: f64| (a + (b - a) * i as f64 / 159.) as u32;
                    panel(
                        dc,
                        577 + i,
                        392,
                        1,
                        11,
                        tone(247., 6.) | tone(239., 102.) << 8 | tone(197., 94.) << 16,
                    );
                }
                label(
                    dc,
                    576,
                    408,
                    267,
                    26,
                    13,
                    false,
                    gray,
                    "低                                高       灰色为无数据",
                );
            }
            label(
                dc,
                575,
                446,
                376,
                39,
                20,
                true,
                ink,
                &["AUCroc", "TSS", "RMSE", "MAE", "Accuracy", "F1"]
                    .iter()
                    .filter_map(|&k| {
                        r.metrics.get(k).map(|v| {
                            format!(
                                "{}  {}",
                                k,
                                v.map(|x| format!("{x:.3}")).unwrap_or("NA".into())
                            )
                        })
                    })
                    .collect::<Vec<_>>()
                    .join("    "),
            );
            label(
                dc,
                575,
                488,
                380,
                66,
                15,
                false,
                gray,
                &if prepared {
                    "已导出训练与验证掩码。未训练模型。".into()
                } else if r.metrics.is_empty() {
                    "由已保存模型投影".to_string()
                } else if r.metrics.contains_key("AUCroc") {
                    format!(
                        "出现点 {}    负样本 {}\n折外汇总，完整输出见结果目录。",
                        r.presences, r.background
                    )
                } else {
                    format!("样本数 {}    折外汇总", r.presences + r.background)
                },
            );
        } else {
            panel(dc, 564, 132, 393, 164, 0xf3f7f3);
            let fname = |p: &Path| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            };
            let csv = if s.form.observations.as_os_str().is_empty() {
                "请选择单物种记录表".to_string()
            } else {
                fname(&s.form.observations)
            };
            label(dc, 579, 148, 365, 30, 16, true, ink, &csv);
            let layers = s
                .form
                .layers
                .iter()
                .map(|p| fname(p))
                .chain(s.form.table_columns.iter().cloned())
                .collect::<Vec<_>>()
                .join("   ");
            label(
                dc,
                579,
                185,
                357,
                94,
                14,
                false,
                teal,
                if layers.is_empty() {
                    "按 Ctrl 多选单波段 GeoTIFF。\n支持 WGS84 经纬度、Web Mercator 和 WGS84 UTM。投影栅格请启用重采样。"
                } else {
                    &layers
                },
            );
            label(dc, 570, 318, 378, 29, 18, true, ink, "数据准备");
            label(dc,570,354,377,181,15,false,gray,"记录表包含 species、longitude 和 latitude。有无数据增加 presence 列。自定义分折时，fold 从 1 开始。\n\n当前和未来环境变量使用相同文件名。掩膜内有效像元需大于 0。\n\n输出写入记录表旁的新目录。重新运行时，只有输入、代码和参数都一致才复用检查点。");
        }
        label(
            dc,
            24,
            631,
            570,
            36,
            13,
            false,
            ink,
            if s.status.is_empty() {
                if SendMessageW(GetDlgItem(hwnd, 141), BM_GETCHECK, 0, 0) == 1 {
                    "旧工程沿用历史 Bigboss 参数。关闭后恢复手动模式。"
                } else if SendMessageW(GetDlgItem(hwnd, 122), BM_GETCHECK, 0, 0) == 1 {
                    "已启用参考参数，适合与 biomod2 进行配对核查。"
                } else {
                    "默认手动参数。对照 biomod2 可在“高级 → 参数预设与校准”中选择参考参数。"
                }
            } else {
                &s.status
            },
        );
        EndPaint(hwnd, &ps);
    }
    fn info(text: impl Into<String>) {
        APP.with(|a| a.borrow_mut().status = text.into());
    }
    unsafe fn command(hwnd: HWND, id: usize) -> Result<(), String> {
        if id == 10 {
            APP.with(|a| a.borrow().progress.cancel());
            info("正在取消，已完成的折将保留。");
            return Ok(());
        }
        if APP.with(|a| a.borrow().task.is_some()) {
            return Ok(());
        }
        if (104..=111).contains(&id) {
            return maps::action(hwnd, id);
        }
        if id == 92 {
            let defaults = Project::default();
            let vals = [
                (112, "10".into()),
                (114, "100".into()),
                (115, "25".into()),
                (77, defaults.parameters.smoothing.to_string()),
                (78, defaults.parameters.mars_penalty.to_string()),
                (79, defaults.parameters.fda_penalty.to_string()),
                (80, "1".into()),
                (81, "1".into()),
                (82, "500".into()),
                (83, "6".into()),
                (84, "16,8".into()),
                (85, "0.01".into()),
                (86, "0.0005".into()),
                (87, "32".into()),
                (88, String::new()),
                (91, String::new()),
            ];
            for (k, v) in vals {
                SetWindowTextW(GetDlgItem(hwnd, k), wide(&v).as_ptr());
            }
            SendMessageW(GetDlgItem(hwnd, 113), CB_SETCURSEL, 0, 0);
            SendMessageW(GetDlgItem(hwnd, 90), CB_SETCURSEL, 0, 0);
            return Ok(());
        }
        if id == 144 {
            let idx = SendMessageW(GetDlgItem(hwnd, 11), CB_GETCURSEL, 0, 0) as usize;
            let (kind, title) = RESPONSE.get(idx).ok_or("请选择响应类型")?;
            let mut info = String::from(
                "指标目标与集成筛选阈值分别设置。BIAS 的筛选值是允许偏离 1 的最大距离。\n\n",
            );
            for m in sdmflow_engine::analysis::metrics(kind)? {
                info.push_str(&format!(
                    "{}  {}　目标 {}　{}\n",
                    m.key, m.title, m.target, m.interpretation
                ));
            }
            MessageBoxW(
                hwnd,
                wide(&info).as_ptr(),
                wide(&format!("评分指标 · {title}")).as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
            return Ok(());
        }
        if id == 103 {
            for ctrl in 95..=97 {
                SendMessageW(GetDlgItem(hwnd, ctrl), CB_SETCURSEL, 0, 0);
            }
            for ctrl in 98..=101 {
                SetWindowTextW(GetDlgItem(hwnd, ctrl), wide("").as_ptr());
            }
            return Ok(());
        }
        if id == 102 {
            let form = read_form(hwnd)?;
            let files = choose(hwnd, 102);
            let Some(file) = files.first() else {
                return Ok(());
            };
            let source = file.parent().ok_or("索引路径无效")?.to_path_buf();
            let paths = choose(hwnd, 2);
            if paths.is_empty() {
                return Ok(());
            }
            let output = source.with_file_name(format!(
                "Sdmflow-Assembly-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| e.to_string())?
                    .as_millis()
            ));
            command(hwnd, 54)?;
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.result = None;
                s.output = Some(output.clone());
                s.progress = Progress::default();
                let progress = s.progress.clone();
                s.task = Some(std::thread::spawn(move || {
                    sdmflow_desktop::project::reassemble(
                        &source, &form, &paths, &output, &progress,
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(Summary {
                        presences: 0,
                        background: 0,
                        metrics: Default::default(),
                        width: 0,
                        height: 0,
                        preview: vec![],
                    })
                }));
            });
            return Ok(());
        }
        if matches!(id, 117 | 119 | 120) {
            protocol::select(hwnd, id);
            return Ok(());
        }
        if matches!(id, 122 | 141) {
            if id == 141 {
                SendMessageW(GetDlgItem(hwnd, 141), BM_SETCHECK, 0, 0);
            }
            if SendMessageW(GetDlgItem(hwnd, id as i32), BM_GETCHECK, 0, 0) == 1 {
                SendMessageW(
                    GetDlgItem(hwnd, if id == 122 { 141 } else { 122 }),
                    BM_SETCHECK,
                    0,
                    0,
                );
            }
            return Ok(());
        }
        if id == 126 {
            for ctrl in [122, 125, 141] {
                SendMessageW(GetDlgItem(hwnd, ctrl), BM_SETCHECK, 0, 0);
            }
            SendMessageW(GetDlgItem(hwnd, 123), CB_SETCURSEL, 0, 0);
            SendMessageW(GetDlgItem(hwnd, 142), CB_SETCURSEL, 0, 0);
            SendMessageW(GetDlgItem(hwnd, 143), CB_SETCURSEL, 0, 0);
            SetWindowTextW(GetDlgItem(hwnd, 124), wide("").as_ptr());
            return Ok(());
        }
        if id == 116 {
            let show = APP.with(|a| {
                let mut s = a.borrow_mut();
                s.reporting = !s.reporting;
                s.reporting
            });
            for i in (95..=103).chain([76, 94, 121, 144]) {
                ShowWindow(GetDlgItem(hwnd, i), if show { SW_HIDE } else { SW_SHOW });
            }
            for i in 117..=120 {
                ShowWindow(GetDlgItem(hwnd, i), if show { SW_SHOW } else { SW_HIDE });
            }
            SetWindowTextW(
                GetDlgItem(hwnd, 116),
                wide(if show {
                    "返回集成设置"
                } else {
                    "ODMAP 研究信息"
                })
                .as_ptr(),
            );
            if show {
                protocol::select(hwnd, 117);
            }
            return Ok(());
        }
        if id == 139 {
            let c = GetDlgItem(hwnd, 131);
            let mut buf = vec![0u16; 65535];
            let n = GetWindowTextW(c, buf.as_mut_ptr(), buf.len() as i32);
            let current = String::from_utf16_lossy(&buf[..n as usize]);
            let current = current.trim();
            if !current.is_empty() && !current.starts_with("栅格|") {
                return Err("请先清空 CSV 优先列，再添加栅格掩膜".into());
            }
            if current.matches('|').count() >= 32 {
                return Err("最多使用 32 张优先掩膜".into());
            }
            if let Some(path) = choose(hwnd, id).pop() {
                let value = format!(
                    "{}|{}",
                    if current.is_empty() {
                        "栅格"
                    } else {
                        current
                    },
                    path.display()
                );
                if value.encode_utf16().count() > 65534 {
                    return Err("掩膜路径总长度超过输入上限".into());
                }
                SetWindowTextW(c, wide(&value).as_ptr());
                invalidate_results(hwnd);
            }
            return Ok(());
        }
        if matches!(id, 137 | 138) {
            let file = if id == 137 {
                let Some(path) = choose(hwnd, id).pop() else {
                    return Ok(());
                };
                Some(path)
            } else {
                None
            };
            invalidate_results(hwnd);
            APP.with(|s| s.borrow_mut().form.template = file);
            return Ok(());
        }
        if matches!(id, 136 | 140) {
            let Some(path) = choose(hwnd, 4).pop() else {
                return Ok(());
            };
            if !path
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case("project.json"))
            {
                return Err("请选择结果目录中的 project.json".into());
            }
            let source = path.parent().ok_or("工程位置无效")?.to_owned();
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_millis();
            let prefix = if id == 140 { "Recovered" } else { "Portable" };
            let output = source.with_file_name(format!("Sdmflow-{prefix}-{stamp}"));
            if APP.with(|a| a.borrow().advanced) {
                command(hwnd, 54)?;
            }
            let progress = Progress::default();
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.result = None;
                s.output = Some(output.clone());
                s.progress = progress.clone();
                s.status = if id == 140 {
                    "正在核对原始文件，缺少时将提示选择备份"
                } else {
                    "正在导出可迁移工程"
                }
                .into();
                let (request, requests) = std::sync::mpsc::channel::<LocateRequest>();
                s.locate = Some(requests);
                let (tx, rx) = std::sync::mpsc::channel();
                s.imported = Some(rx);
                s.task = Some(std::thread::spawn(move || {
                    let summary = if id == 140 {
                        sdmflow_desktop::project::recover_portable(
                            &source,
                            &output,
                            &progress,
                            |missing| {
                                let (reply, answer) = std::sync::mpsc::channel();
                                if request
                                    .send(LocateRequest {
                                        path: missing.to_owned(),
                                        reply,
                                    })
                                    .is_err()
                                {
                                    return vec![];
                                }
                                loop {
                                    match answer.recv_timeout(std::time::Duration::from_millis(200))
                                    {
                                        Ok(files) => return files,
                                        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                                            if !progress.cancelled() =>
                                        {
                                            continue
                                        }
                                        Err(_) => return vec![],
                                    }
                                }
                            },
                        )
                    } else {
                        sdmflow_desktop::project::export_portable(&source, &output, &progress)
                    }
                    .map_err(|e| e.to_string())?;
                    let project = Project::load_for_preparation(&output.join("project.json"))
                        .map_err(|e| e.to_string())?;
                    tx.send(project).map_err(|_| "工程窗口已关闭".to_owned())?;
                    Ok(summary)
                }));
            });
            return Ok(());
        }
        if id == 134 {
            SendMessageW(GetDlgItem(hwnd, 128), BM_SETCHECK, 0, 0);
            for ctrl in [129, 130, 131, 132, 135] {
                SetWindowTextW(
                    GetDlgItem(hwnd, ctrl),
                    wide(if ctrl == 130 { "1" } else { "" }).as_ptr(),
                );
            }
            return Ok(());
        }
        if matches!(id, 54 | 76 | 94 | 121 | 127) {
            if APP.with(|a| a.borrow().reporting) {
                command(hwnd, 116)?;
            }
            let (advanced, learning, assembly, method, sampling) = APP.with(|a| {
                let mut s = a.borrow_mut();
                if id == 54 {
                    s.advanced = !s.advanced
                }
                if id == 127 {
                    s.advanced = true;
                }
                s.sampling = id == 127;
                s.method = s.advanced && id == 121 && !s.method;
                s.learning = s.advanced && id == 76 && !s.learning;
                s.assembly = s.advanced && id == 94 && !s.assembly;
                (s.advanced, s.learning, s.assembly, s.method, s.sampling)
            });
            for i in (1..=103).chain(112..=116).chain(121..=144) {
                if i == 54 {
                    continue;
                }
                let show = match i {
                    1..=53 => !advanced,
                    76 | 94 | 121 => advanced,
                    122..=126 | 137 | 138 | 141 | 142 | 143 => method,
                    127 => !advanced,
                    128..=136 | 139 | 140 => sampling,
                    55..=75 => advanced && !learning && !assembly && !method && !sampling,
                    77..=93 | 112..=115 => learning,
                    _ => assembly,
                };
                ShowWindow(GetDlgItem(hwnd, i), if show { SW_SHOW } else { SW_HIDE });
            }
            for id in [104, 110] {
                ShowWindow(
                    GetDlgItem(hwnd, id),
                    if advanced { SW_HIDE } else { SW_SHOW },
                );
            }
            for (ctrl, name) in [
                (
                    121,
                    if method {
                        "公式与树参数"
                    } else {
                        "参数预设与校准"
                    },
                ),
                (54, if advanced { "返回" } else { "高级" }),
                (
                    76,
                    if learning {
                        "公式与树参数"
                    } else {
                        "其他模型与调参"
                    },
                ),
                (
                    94,
                    if assembly {
                        "公式与树参数"
                    } else {
                        "集成成员与筛选"
                    },
                ),
            ] {
                SetWindowTextW(GetDlgItem(hwnd, ctrl), wide(name).as_ptr());
            }
            return Ok(());
        }
        if matches!(id, 49 | 50) {
            let Some(mut path) = APP.with(|a| a.borrow().output.clone()) else {
                return Err("尚无结果".into());
            };
            if id == 50 {
                if !path.join("report.html").is_file() && path.join("runs.json").is_file() {
                    path.push("PA1_RUN1");
                }
                path.push("report.html");
            }
            if !path.exists() {
                return Err("结果文件已移动或暂不可用".into());
            }
            let ret = windows_sys::Win32::UI::Shell::ShellExecuteW(
                hwnd,
                wide("open").as_ptr(),
                wide(&path.to_string_lossy()).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if ret as usize <= 32 {
                return Err("无法打开结果".into());
            }
            return Ok(());
        }
        if id == 48 {
            let mut choice = choose(hwnd, 48);
            let Some(file) = choice.pop() else {
                return Ok(());
            };
            let previous = file.parent().ok_or("模型目录无效")?.to_owned();
            let layers = choose(hwnd, 2);
            if layers.is_empty() {
                return Ok(());
            }
            let output = previous.with_file_name(format!(
                "Sdmflow-Forecast-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| e.to_string())?
                    .as_millis()
            ));
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.output = Some(output.clone());
                s.result = None;
                s.progress = Progress::default();
                let progress = s.progress.clone();
                s.task = Some(std::thread::spawn(move || {
                    sdmflow_desktop::project::forecast(&previous, &layers, &output, &progress)
                        .map_err(|e| e.to_string())
                }));
            });
            return Ok(());
        }
        if matches!(id, 1 | 2 | 4 | 5 | 6 | 8 | 51) {
            let mut files = choose(hwnd, id);
            if files.is_empty() {
                return Ok(());
            }
            let fields = if id == 1 {
                let mut input = csv::ReaderBuilder::new()
                    .trim(csv::Trim::All)
                    .from_path(&files[0])
                    .map_err(|e| e.to_string())?;
                input
                    .headers()
                    .map_err(|e| e.to_string())?
                    .iter()
                    .filter(|s| s.starts_with("var_"))
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            } else {
                vec![]
            };
            if id == 2
                && files
                    .iter()
                    .any(|p| p.extension().is_some_and(|v| v.eq_ignore_ascii_case("csv")))
            {
                return Err("请在记录 CSV 使用 var_ 前缀列；当前环境层选择 GeoTIFF。".into());
            }
            if id == 4 {
                let dir = files[0].parent().ok_or("无效工程位置")?.to_owned();
                let p = if dir.join("preparation.json").is_file() {
                    Project::load_for_preparation(&files[0])
                } else {
                    Project::load(&files[0])
                }
                .map_err(|e| e.to_string())?;
                let saved = if files[0]
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("project.json"))
                {
                    sdmflow_desktop::project::restore(&dir).map_err(|e| e.to_string())?
                } else {
                    None
                };
                let ready = saved.is_some();
                set_form(hwnd, &p);
                APP.with(|a| {
                    let mut s = a.borrow_mut();
                    s.form = p;
                    s.result = saved;
                    s.output = ready.then_some(dir);
                });
                info(if ready {
                    "已恢复上次完成的结果。更改设置后需要重新建模。"
                } else {
                    "工程已载入，运行前请核对输入和设置。"
                });
            } else if id == 5 {
                let p = read_form(hwnd)?;
                if p.observations.as_os_str().is_empty()
                    || (p.layers.is_empty() && p.table_columns.is_empty())
                {
                    return Err("请选择记录和环境层。".into());
                }
                let file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&files[0])
                    .map_err(|e| e.to_string())?;
                serde_json::to_writer_pretty(file, &p).map_err(|e| e.to_string())?;
                info(format!("工程已保存至 {}", files[0].display()));
            } else {
                APP.with(|a| {
                    let mut s = a.borrow_mut();
                    s.result = None;
                    s.status.clear();
                    match id {
                        51 => s.form.evaluation = files.pop(),
                        1 => {
                            s.form.observations = files.remove(0);
                            if !fields.is_empty() {
                                s.form.layers.clear();
                                s.form.mask = None;
                                s.form.template = None;
                                s.form.scenarios.clear();
                            }
                            s.form.table_columns = fields;
                        }
                        2 => {
                            s.form.layers = files;
                            s.form.table_columns.clear();
                            s.form.scenarios.clear()
                        }
                        6 => s.form.mask = files.pop(),
                        8 => {
                            let prefix = files[0]
                                .parent()
                                .and_then(|d| d.file_name())
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let key = if !prefix.is_empty()
                                && prefix
                                    .chars()
                                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
                                && prefix.to_lowercase() != "current"
                            {
                                prefix
                            } else {
                                format!("scenario_{}", s.form.scenarios.len() + 1)
                            };
                            s.status = format!("情景  {key}");
                            s.form.scenarios.insert(key, files);
                        }
                        _ => {}
                    }
                })
            }
        } else if matches!(id, 7 | 9 | 52) {
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.result = None;
                s.status.clear();
                if id == 52 {
                    s.form.evaluation = None
                } else if id == 7 {
                    s.form.mask = None
                } else {
                    s.form.scenarios.clear()
                }
            })
        } else if id == 3 || id == 133 {
            let form = read_form(hwnd)?;
            let preparing = id == 133;
            if preparing && APP.with(|a| a.borrow().advanced) {
                command(hwnd, 54)?;
            }
            if form.observations.as_os_str().is_empty()
                || (form.layers.is_empty() && form.table_columns.is_empty())
            {
                return Err("请先选择记录表和当前环境层。".into());
            }
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_millis();
            let output = form.observations.with_file_name(if preparing {
                format!("Sdmflow-Check-{time}")
            } else {
                format!("Sdmflow-{time}")
            });
            let progress = Progress::default();
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.form = form.clone();
                s.output = Some(output.clone());
                s.result = None;
                s.progress = progress.clone();
                s.status = "准备计算…".into();
                s.task = Some(std::thread::spawn(move || {
                    if preparing {
                        sdmflow_desktop::project::prepare(&form, &output, &progress)
                            .and_then(|_| {
                                sdmflow_desktop::project::restore(&output)?
                                    .ok_or_else(|| "SDMFLOW_PREPARATION_MISSING".into())
                            })
                            .map_err(|e| e.to_string())
                    } else {
                        sdmflow_desktop::project::run_with(&form, &output, &progress)
                            .map_err(|e| e.to_string())
                    }
                }));
            })
        }
        Ok(())
    }
    unsafe fn apply(hwnd: HWND, id: usize) {
        if let Err(e) = command(hwnd, id) {
            info(e)
        }
        update(hwnd)
    }
    unsafe fn invalidate_results(hwnd: HWND) {
        let changed = APP.with(|a| {
            let Ok(mut s) = a.try_borrow_mut() else {
                return false;
            };
            if s.task.is_some() || s.result.is_none() {
                return false;
            }
            s.result = None;
            s.output = None;
            s.status = "设置已变更，请重新运行。已有文件仍保留在原结果目录。".into();
            true
        });
        if changed {
            update(hwnd)
        }
    }
    unsafe fn update(hwnd: HWND) {
        let busy = APP.with(|a| a.borrow().task.is_some());
        let ready = APP.with(|app| {
            let s = app.borrow();
            s.result.is_some() && s.output.is_some()
        });
        for id in 1..=144 {
            let c = GetDlgItem(hwnd, id);
            if !c.is_null() {
                EnableWindow(
                    c,
                    if matches!(id, 49 | 50 | 104) {
                        (ready
                            && !busy
                            && APP.with(|a| {
                                let s = a.borrow();
                                let Some(path) = s.output.as_ref() else {
                                    return false;
                                };
                                match id {
                                    50 => {
                                        path.join("report.html").is_file()
                                            || path.join("runs.json").is_file()
                                    }
                                    104 => {
                                        s.result.as_ref().is_some_and(|r| r.width != 0)
                                            || path.join("ensembles").is_dir()
                                    }
                                    _ => true,
                                }
                            })) as i32
                    } else if id == 141 {
                        let legacy = SendMessageW(c, BM_GETCHECK, 0, 0) == 1;
                        SetWindowTextW(
                            c,
                            wide(if legacy {
                                "Bigboss（旧工程，取消后关闭）"
                            } else {
                                "Bigboss（未设置）"
                            })
                            .as_ptr(),
                        );
                        (!busy && legacy) as i32
                    } else if id == 10 {
                        busy as i32
                    } else {
                        (!busy && (id != 43 || sdmflow_desktop::maxent_runner::installed())) as i32
                    },
                );
            }
        }
        InvalidateRect(hwnd, null(), 0);
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_PAINT => APP.with(|a| paint(hwnd, &a.borrow())),
            WM_MOUSEWHEEL | WM_LBUTTONUP | WM_LBUTTONDOWN | WM_MOUSEMOVE
                if APP.with(|a| a.borrow().atlas.is_some()) =>
            {
                maps::on_mouse(hwnd, msg, w, l)
            }
            WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize && w & 65535 == 117 => apply(hwnd, 117),
            WM_COMMAND if w >> 16 == EN_CHANGE as usize && w & 65535 == 118 => protocol::edit(hwnd),
            WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize && w & 65535 == 105 => apply(hwnd, 105),
            WM_COMMAND
                if (w >> 16 == EN_CHANGE as usize
                    || w >> 16 == CBN_SELCHANGE as usize
                    || w >> 16 == 0)
                    && matches!(w&65535,11..=47|53|55..=75|77..=93|95..=101|103|112..=115|122..=126|128..=132|134|135|141|142|143)
                    && w & 65535 != 11 =>
            {
                invalidate_results(hwnd);
                if w >> 16 == 0 {
                    apply(hwnd, w & 65535)
                }
            }
            WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize && w & 65535 == 11 => {
                invalidate_results(hwnd);
                let idx = SendMessageW(GetDlgItem(hwnd, 11), CB_GETCURSEL, 0, 0) as usize;
                if let Some((response, _)) = RESPONSE.get(idx) {
                    sync_scores(hwnd, response, None, None);
                    SetWindowTextW(GetDlgItem(hwnd, 98), wide("").as_ptr());
                }
                let binary = idx < 2;
                if idx != 0 {
                    SendMessageW(GetDlgItem(hwnd, 128), BM_SETCHECK, 0, 0);
                    for ctrl in [129, 130, 131, 132, 135] {
                        SetWindowTextW(
                            GetDlgItem(hwnd, ctrl),
                            wide(if ctrl == 130 { "1" } else { "" }).as_ptr(),
                        );
                    }
                }
                if !binary {
                    SetWindowTextW(GetDlgItem(hwnd, 124), wide("").as_ptr());
                    SendMessageW(GetDlgItem(hwnd, 125), BM_SETCHECK, 0, 0);
                }
                let factor = idx == 5 || idx == 6;
                SendMessageW(
                    GetDlgItem(hwnd, 14),
                    CB_SETCURSEL,
                    if binary { 0 } else { 1 },
                    0,
                );
                SendMessageW(
                    GetDlgItem(hwnd, 17),
                    CB_SETCURSEL,
                    if factor { 4 } else { 0 },
                    0,
                );
                SendMessageW(GetDlgItem(hwnd, 15), CB_SETCURSEL, 0, 0);
                SetWindowTextW(GetDlgItem(hwnd, 29), wide("").as_ptr());
                for (i, &name) in MODELS.iter().enumerate() {
                    let valid = binary
                        || if factor {
                            matches!(name, "CTA" | "DNN" | "FDA" | "MARS" | "RF" | "XGBOOST")
                                || idx == 6 && matches!(name, "GAM" | "GLM")
                        } else {
                            matches!(
                                name,
                                "CTA" | "DNN" | "GAM" | "GBM" | "GLM" | "MARS" | "RF" | "XGBOOST"
                            )
                        };
                    let h = GetDlgItem(hwnd, 30 + i as i32);
                    SendMessageW(
                        h,
                        BM_SETCHECK,
                        if valid
                            && if binary {
                                matches!(name, "GLM" | "SRE")
                            } else if factor {
                                name == "CTA"
                            } else {
                                name == "GLM"
                            }
                        {
                            1
                        } else {
                            0
                        },
                        0,
                    );
                }
                if idx != 0 {
                    SetWindowTextW(GetDlgItem(hwnd, 44), wide("1").as_ptr());
                }
                info(if binary {
                    "请检查出现点与实测缺失标签。"
                } else if factor {
                    "response 用从 0 连续编号的类别，有序分类从低到高编码。"
                } else {
                    "用 response 列记录数值，默认等权拟合。"
                });
                update(hwnd);
            }
            WM_COMMAND if w >> 16 == 0 => apply(hwnd, w & 65535),
            WM_TIMER => {
                let pending = APP.with(|app| {
                    app.borrow()
                        .locate
                        .as_ref()
                        .and_then(|rx| rx.try_recv().ok())
                });
                if let Some(request) = pending {
                    let files = choose_named(hwnd, 140, Some(&request.path));
                    let _ = request.reply.send(files);
                    return 0;
                }
                let changed = APP.with(|a| {
                    let mut s = a.borrow_mut();
                    if let Some(browser) = s.atlas.as_mut() {
                        return browser.poll();
                    }
                    if !s.task.as_ref().is_some_and(|task| task.is_finished()) {
                        if s.task.is_some() {
                            let status = s.progress.current();
                            if !status.is_empty() && s.status != status {
                                s.status = status;
                                return true;
                            }
                        }
                        return false;
                    }
                    if let Some(job) = s.task.take() {
                        s.locate = None;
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
                    let imported = APP.with(|a| {
                        let mut s = a.borrow_mut();
                        if s.task.is_some() {
                            return None;
                        }
                        s.imported.take().and_then(|rx| rx.try_recv().ok())
                    });
                    if let Some(project) = imported {
                        let result = APP.with(|a| a.borrow_mut().result.take());
                        set_form(hwnd, &project);
                        APP.with(|a| {
                            let mut s = a.borrow_mut();
                            s.form = project;
                            s.result = result;
                        });
                    }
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
            1008,
            719,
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
        controls(hwnd, font, module);
        if SetTimer(hwnd, 1, 250, None) == 0 {
            std::process::exit(1)
        }
        if test {
            for i in [
                1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
            ] {
                assert!(!GetDlgItem(hwnd, i).is_null());
            }
            for id in 30..44 {
                assert!(!GetDlgItem(hwnd, id).is_null())
            }
            let original = read_form(hwnd).unwrap();
            assert_eq!(original.alignment, "strict");
            assert_eq!(original.member_source, "full");
            let mut chosen = original.clone();
            chosen.selection_metric = Some("TSS".into());
            chosen.tuning_metric = Some("FAR".into());
            chosen.selection_dataset = "validation".into();
            chosen.member_source = "folds".into();
            chosen.score_threshold = Some(0.7);
            chosen.cv = "biomod_kfold".into();
            chosen.tree.cta_xval = 5;
            chosen.prevalence = Some(0.42);
            chosen.reference_sampling = true;
            chosen.aggregation = 2;
            chosen.background_sizes = vec![25, 70];
            chosen.factor_priority = vec!["优先".into(), "补充".into()];
            chosen.pa_seed = Some(314);
            chosen.models_pa.insert("GLM".into(), vec![1, 3]);
            chosen.scale_models = true;
            chosen.dnn_recipe = "cito_lower".into();
            chosen.workers = 4;
            chosen.reference_options = true;
            chosen.parameters.ordinal_method = "link".into();
            chosen.parameters.regression_loss = "mse".into();
            chosen.curve_points = 33;
            chosen.surface_points = 17;
            chosen.odmap.insert(1, "高山样地".into());
            chosen.weight_decay = Some(1.6);
            chosen.chosen_members = vec!["PA1_RUN2_GLM".into()];
            set_form(hwnd, &chosen);
            let read = read_form(hwnd).unwrap();
            assert_eq!(read.member_source, "folds");
            assert_eq!(read.score_threshold, Some(0.7));
            assert_eq!(read.cv, "biomod_kfold");
            assert_eq!(read.tree.cta_xval, 5);
            assert_eq!(read.prevalence, Some(0.42));
            assert_eq!(read.background_sizes, vec![25, 70]);
            assert!(read.reference_sampling);
            assert_eq!(read.aggregation, 2);
            assert_eq!(read.factor_priority, chosen.factor_priority);
            chosen.factor_priority.clear();
            chosen.priority_masks = vec![
                PathBuf::from(r"数据\优先, 一.tif"),
                PathBuf::from(r"数据\备选.tif"),
            ];
            set_form(hwnd, &chosen);
            let masks = read_form(hwnd).unwrap();
            assert!(masks.factor_priority.is_empty());
            assert_eq!(masks.priority_masks, chosen.priority_masks);
            assert_eq!(read.pa_seed, Some(314));
            assert_eq!(read.models_pa, chosen.models_pa);
            assert_eq!(read.workers, 4);
            assert!(read.reference_options && read.scale_models);
            assert_eq!(read.dnn_recipe, "cito_lower");
            assert_eq!(read.parameters.ordinal_method, "link");
            assert_eq!(read.parameters.regression_loss, "mse");
            assert_eq!((read.curve_points, read.surface_points), (33, 17));
            assert_eq!(read.odmap, chosen.odmap);
            assert_eq!(read.weight_decay, Some(1.6));
            assert_eq!(read.selection_metric, chosen.selection_metric);
            assert_eq!(read.tuning_metric, chosen.tuning_metric);
            assert_eq!(read.chosen_members, chosen.chosen_members);
            set_form(hwnd, &original);
            SendMessageW(hwnd, WM_COMMAND, 54, 0);
            SendMessageW(hwnd, WM_COMMAND, 121, 0);
            assert!(APP.with(|a| a.borrow().method));
            SendMessageW(hwnd, WM_COMMAND, 126, 0);
            assert_eq!(read_form(hwnd).unwrap().prevalence, None);
            assert!(!read_form(hwnd).unwrap().bigboss_options);
            assert_eq!(read_form(hwnd).unwrap().dnn_recipe, "inherit");
            assert_eq!(read_form(hwnd).unwrap().workers, 1);
            SendMessageW(hwnd, WM_COMMAND, 94, 0);
            assert!(!APP.with(|a| a.borrow().method));
            assert!(APP.with(|a| a.borrow().assembly));
            SendMessageW(hwnd, WM_COMMAND, 116, 0);
            assert_eq!(SendMessageW(GetDlgItem(hwnd, 117), CB_GETCOUNT, 0, 0), 41);
            SendMessageW(
                GetDlgItem(hwnd, 118),
                windows_sys::Win32::UI::Controls::EM_REPLACESEL,
                1,
                wide("样地研究").as_ptr() as isize,
            );
            SendMessageW(hwnd, WM_COMMAND, 120, 0);
            SendMessageW(
                GetDlgItem(hwnd, 118),
                windows_sys::Win32::UI::Controls::EM_REPLACESEL,
                1,
                wide("研究组").as_ptr() as isize,
            );
            SendMessageW(hwnd, WM_COMMAND, 119, 0);
            let edited = read_form(hwnd).unwrap();
            assert_eq!(edited.odmap[&1], "样地研究");
            assert_eq!(edited.odmap[&2], "研究组");
            SendMessageW(hwnd, WM_COMMAND, 116, 0);
            set_form(hwnd, &original);
            SendMessageW(hwnd, WM_COMMAND, 54, 0);
            assert!(!APP.with(|a| a.borrow().assembly));
            assert_eq!(original.folds, 5);
            assert_eq!(original.pa_repetitions, 1);
            assert_eq!(original.cv_repetitions, 1);
            assert!(!original.tune);
            assert_eq!(original.formula, "simple");
            assert_eq!(original.interactions, 0);
            assert_eq!(original.parameters.dnn_layers, vec![16, 8]);
            assert_eq!(original.parameters.maxent_iterations, 500);
            assert!(original.grid.is_empty());
            for id in 54..=103 {
                assert!(!GetDlgItem(hwnd, id).is_null());
            }
            SendMessageW(hwnd, WM_COMMAND, 54, 0);
            assert!(APP.with(|a| a.borrow().advanced));
            SendMessageW(hwnd, WM_COMMAND, 76, 0);
            assert!(APP.with(|a| a.borrow().learning));
            assert_eq!(read_form(hwnd).unwrap().parameters.dnn_layers, vec![16, 8]);
            SendMessageW(hwnd, WM_COMMAND, 76, 0);
            assert!(!APP.with(|a| a.borrow().learning));
            SendMessageW(hwnd, WM_COMMAND, 54, 0);
            assert!(!APP.with(|a| a.borrow().advanced));
            for mode in 2..7 {
                SendMessageW(GetDlgItem(hwnd, 11), CB_SETCURSEL, mode, 0);
                SendMessageW(hwnd, WM_COMMAND, ((CBN_SELCHANGE as usize) << 16) | 11, 0);
                let p = read_form(hwnd).unwrap();
                assert_eq!(p.weights, "uniform");
                assert_eq!(p.models, if mode >= 5 { vec!["CTA"] } else { vec!["GLM"] });
            }
            set_form(hwnd, &original);
            assert_eq!(original.em_by, "PA+run");
            for id in 44..=53 {
                assert!(!GetDlgItem(hwnd, id).is_null());
            }
            assert_eq!(original.models, ["GLM", "SRE"]);
            assert_eq!(original.weights, "balanced");
            SendMessageW(hwnd, WM_COMMAND, 3, 0);
            APP.with(|app| assert!(!app.borrow().status.is_empty()));
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            let temp = tempfile::tempdir().unwrap();
            let source = temp.path().join("hidden window validation.csv");
            let mut rows = String::from("species,response,fold,var_t\n");
            for i in 0..60 {
                rows.push_str(&format!(
                    "sp,{},{},{}\n",
                    u8::from(i % 10 > 4),
                    i % 3 + 1,
                    i % 10
                ))
            }
            std::fs::write(&source, &rows).unwrap();
            let prepared = Project {
                observations: source.clone(),
                models: vec!["GLM".into()],
                table_columns: vec!["var_t".into()],
                cv: "user".into(),
                response: "binary".into(),
                weights: "uniform".into(),
                ..Project::default()
            };
            APP.with(|s| s.borrow_mut().form = prepared.clone());
            set_form(hwnd, &prepared);
            SendMessageW(hwnd, WM_COMMAND, 127, 0);
            assert!(APP.with(|a| a.borrow().sampling));
            for id in 127..=135 {
                assert!(!GetDlgItem(hwnd, id).is_null());
            }
            SendMessageW(hwnd, WM_COMMAND, 133, 0);
            let precheck = std::time::Instant::now();
            while APP.with(|a| a.borrow().task.is_some()) && precheck.elapsed().as_secs() < 15 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                SendMessageW(hwnd, WM_TIMER, 1, 0);
            }
            APP.with(|app| {
                let s = app.borrow();
                let dir = s.output.as_ref().unwrap();
                assert!(dir.join("preparation.json").is_file(), "{}", s.status);
                assert!(!dir.join("models.json").exists());
                assert!(s.result.is_some());
                assert!(!s.advanced);
            });
            SendMessageW(hwnd, WM_COMMAND, 3, 0);
            let start = std::time::Instant::now();
            while APP.with(|a| a.borrow().task.is_some()) && start.elapsed().as_secs() < 15 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                SendMessageW(hwnd, WM_TIMER, 1, 0);
            }
            APP.with(|cell| {
                let state = cell.borrow();
                assert!(state.result.is_some(), "{}", state.status);
                let path = state.output.as_ref().unwrap();
                assert!(path.join("models.json").is_file());
                assert!(path.join("report.html").is_file());
                assert!(path.join("current/predictions.csv").is_file());
            });
            assert_eq!(std::fs::read_to_string(&source).unwrap(), rows);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            assert!(sdmflow_desktop::project::restore(
                &APP.with(|a| a.borrow().output.clone().unwrap())
            )
            .unwrap()
            .is_some());
            for id in 104..=111 {
                assert!(!GetDlgItem(hwnd, id).is_null());
            }
            for id in 95..=103 {
                assert!(!GetDlgItem(hwnd, id).is_null());
            }
            SetWindowTextW(GetDlgItem(hwnd, 19), wide("729").as_ptr());
            SendMessageW(hwnd, WM_COMMAND, ((EN_CHANGE as usize) << 16) | 19, 0);
            assert!(APP.with(|app| app.borrow().result.is_none()));
            let file = temp.path().join("raster");
            std::fs::create_dir(&file).unwrap();
            {
                let mut enc = tiff::encoder::TiffEncoder::new(
                    std::fs::File::create(file.join("probability.tif")).unwrap(),
                )
                .unwrap();
                let mut layer = enc
                    .new_image::<tiff::encoder::colortype::Gray32Float>(6, 4)
                    .unwrap();
                use tiff::tags::Tag;
                layer
                    .encoder()
                    .write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
                    .unwrap();
                layer
                    .encoder()
                    .write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., 4., 0.][..])
                    .unwrap();
                layer
                    .encoder()
                    .write_tag(
                        Tag::GeoKeyDirectoryTag,
                        &[
                            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
                        ][..],
                    )
                    .unwrap();
                layer.write_data(&[0.4f32; 24]).unwrap();
            }
            std::fs::write(file.join("layers.json"), r#"{"outputs":["probability"]}"#).unwrap();
            APP.with(|a| a.borrow_mut().output = Some(file));
            SendMessageW(hwnd, WM_COMMAND, 104, 0);
            assert!(APP.with(|a| a.borrow().atlas.is_some()));
            SendMessageW(hwnd, WM_COMMAND, 106, 0);
            let started = std::time::Instant::now();
            while !APP.with(|a| a.borrow().atlas.as_ref().is_some_and(|m| m.is_ready()))
                && started.elapsed().as_secs() < 6
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
                SendMessageW(hwnd, WM_TIMER, 1, 0);
            }
            assert!(APP.with(|a| a.borrow().atlas.as_ref().unwrap().is_ready()));
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            SendMessageW(hwnd, WM_COMMAND, 109, 0);
            assert!(APP.with(|a| a.borrow().atlas.is_none()));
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
