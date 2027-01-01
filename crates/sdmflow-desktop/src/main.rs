#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args_os().skip(1);
    if let Some(flag) = args.next() {
        if flag == "--example-worldclim" {
            let (Some(input), Some(out)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            if args.next().is_some() {
                std::process::exit(2);
            }
            if let Err(error) =
                sdmflow_desktop::example::export_variant(out.as_ref(), Some(input.as_ref()))
            {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
        if flag == "--example" {
            let Some(out) = args.next() else {
                std::process::exit(2)
            };
            if args.next().is_some() {
                std::process::exit(2);
            }
            if let Err(error) = sdmflow_desktop::example::export(out.as_ref()) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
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
            let project = sdmflow_desktop::project::Project::load_assembly(settings.as_ref());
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
        if flag == "--project-batch" || flag == "--projection-catalog" {
            use sdmflow_desktop::project::{project_batch, projection_catalog, Project};
            let (Some(root), Some(second)) = (args.next(), args.next()) else {
                std::process::exit(2)
            };
            let run = || -> Result<(), Box<dyn std::error::Error>> {
                if flag == "--projection-catalog" {
                    if args.next().is_some() {
                        return Err("SDMFLOW_ARGUMENTS".into());
                    }
                    let ids = projection_catalog(root.as_ref())?;
                    use std::io::Write;
                    std::fs::File::create_new(second)?
                        .write_all(&serde_json::to_vec_pretty(&ids)?)?;
                } else {
                    let out = args.next().ok_or("SDMFLOW_OUTPUT_PATH")?;
                    if args.next().is_some() {
                        return Err("SDMFLOW_ARGUMENTS".into());
                    }
                    let p = Project::load_projection(second.as_ref())?;
                    project_batch(root.as_ref(), &p, out.as_ref(), &Default::default())?;
                }
                Ok(())
            };
            if let Err(e) = run() {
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
        if flag == "--enmeval" {
            let (Some(file), Some(out), None) = (args.next(), args.next(), args.next()) else {
                std::process::exit(2)
            };
            let result = sdmflow_desktop::project::Project::load_for_preparation(file.as_ref())
                .and_then(|p| {
                    sdmflow_desktop::project::enmeval::run(&p, out.as_ref(), &Default::default())
                });
            if let Err(e) = result {
                eprintln!("{e}");
                std::process::exit(1);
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
    mod controls;
    mod desk;
    mod ensemble;
    mod layout;
    mod maps;
    mod overlay;
    mod projection;
    mod protocol;
    mod render;
    mod scenario;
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
        ui: desk::Ui,
        editor: ensemble::Editor,
        projection: projection::Session,
        blank_form: Vec<u8>,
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
        ("EMfreq", "众数频率（附众数图）"),
    ];

    unsafe fn choose(hwnd: HWND, id: usize) -> Vec<PathBuf> {
        choose_named(hwnd, id, None)
    }
    unsafe fn choose_named(hwnd: HWND, id: usize, original: Option<&Path>) -> Vec<PathBuf> {
        let mut buf = vec![0u16; 65536];
        let multi = matches!(id, 2 | 8 | 140 | 197 | 243);
        let (pattern, caption) = match id {
            197 => (
                "环境变量\0*.tif;*.tiff;*.csv\0",
                "选择当前环境变量图层，或一个包含预测变量的 CSV",
            ),
            243 => (
                "已有预测\0*.tif;*.tiff;*.csv\0",
                "选择同一情景的模型预测栅格（如 GLM.tif、SRE.tif），或一个模型列 CSV",
            ),
            167 => (
                "评分文件\0metrics.json\0JSON\0*.json\0",
                "载入单次建模结果中的 metrics.json",
            ),
            173 => (
                "WorldClim 2.1\0wc2.1_2.5m_bio_1.tif\0",
                "选择已解压的 wc2.1_2.5m_bio_1.tif，BIO7 和 BIO12 应在同一目录",
            ),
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
        // 切换工程前丢弃旧预览，先装载新字段再恢复文字变更通知。
        SetWindowTextW(GetDlgItem(hwnd, 163), wide("").as_ptr());
        APP.with(|a| {
            let mut s = a.borrow_mut();
            s.form.odmap = p.odmap.clone();
            s.ui.clear_preview();
            s.ui.project.clear();
            s.ui.error = false;
            s.ui.back = layout::Page::Data;
        });
        SendMessageW(GetDlgItem(hwnd, 117), CB_SETCURSEL, 0, 0);
        protocol::select(hwnd, 117);
        ensemble::load(hwnd, p);
        projection::load(hwnd, p);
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
        p.ensemble = param(17, &ensemble::methods(&p.response))?;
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
        p.ensemble_rules = APP.with(|a| a.borrow().editor.rules.clone());
        if p.ensemble_rules.is_empty() {
            let score = param(96, &metric_options(&p.response, true))?;
            p.selection_metric = (score != "auto").then_some(score);
            p.score_threshold = if text(98).is_empty() {
                None
            } else {
                Some(text(98).parse().map_err(|_| err)?)
            };
        } else {
            p.selection_metric = None;
            p.score_threshold = None;
        }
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
        p.user_scores = ensemble::parse_scores(&text(101))?;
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

    fn info(text: impl Into<String>) {
        APP.with(|a| a.borrow_mut().status = text.into());
    }
    unsafe fn command(hwnd: HWND, id: usize) -> Result<(), String> {
        if id == 157 {
            return desk::action(hwnd, id);
        }
        if id == 10 {
            APP.with(|a| a.borrow().progress.cancel());
            info("正在取消，已完成的折将保留。");
            return Ok(());
        }
        if APP.with(|a| a.borrow().task.is_some()) {
            return Ok(());
        }
        if id == 172 || id == 173 {
            return open_example(hwnd, id == 173);
        }
        if matches!(id, 178 | 180 | 181 | 183) {
            return ensemble::edit(hwnd, id);
        }
        if matches!(id, 184..=186) {
            return desk::action(hwnd, id);
        }
        if matches!(id,188|189|192|193|195..=198|200..=215|220..=236|238|240|241|243|245..=247) {
            return projection::action(hwnd, id as i32);
        }
        if matches!(id, 54 | 76 | 94 | 116 | 121 | 127 | 150..=162 | 165..=169 | 171) {
            return desk::action(hwnd, id);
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
                "绝对阈值包含边界。BIAS 按与 1 的距离筛选，误差、FAR、POFD 用上限，其余用下限。\n参考规则不含边界。RMSE、MSE、MAE、Max_error 使用组内最优值加容差，其余须大于阈值。\n\n",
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
            ensemble::reset(hwnd);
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
        if matches!(id, 49 | 50 | 164 | 182 | 187) {
            let Some(mut path) = APP.with(|a| a.borrow().output.clone()) else {
                return Err("尚无结果".into());
            };
            if id == 164 {
                path.push("statistics.html");
            }
            if id == 182 {
                path.push("ensembles/index.html");
                if !path.is_file() || !APP.with(|a| a.borrow().result.is_some()) {
                    return Err("尚无可用的集成结果页。".into());
                }
            }
            if id == 187 {
                path.push("projection/index.html");
                if !path.is_file() || !APP.with(|a| a.borrow().result.is_some()) {
                    return Err("尚无可用的投影结果页。".into());
                }
            }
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
            let files = choose(hwnd, id);
            load_files(hwnd, id, files)?;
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
                    s.form.scenarios.clear();
                    projection::prune(&mut s);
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
    unsafe fn choose_folder(hwnd: HWND, prompt: &str) -> Result<Option<PathBuf>, String> {
        use windows_sys::Win32::{
            System::Com::{
                CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
            },
            UI::Shell::{
                SHBrowseForFolderW, SHGetPathFromIDListEx, BIF_EDITBOX, BIF_NEWDIALOGSTYLE,
                BIF_RETURNONLYFSDIRS, BROWSEINFOW, GPFIDL_DEFAULT,
            },
        };
        let title = wide(prompt);
        let mut name = [0u16; 260];
        let browse = BROWSEINFOW {
            hwndOwner: hwnd,
            pszDisplayName: name.as_mut_ptr(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
            ..Default::default()
        };
        if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return Err("无法打开目录选择器。".into());
        }
        let pid = SHBrowseForFolderW(&browse);
        let selection = if pid.is_null() {
            Ok(None)
        } else {
            let mut path = vec![0u16; 32768];
            let valid =
                SHGetPathFromIDListEx(pid, path.as_mut_ptr(), path.len() as u32, GPFIDL_DEFAULT);
            CoTaskMemFree(pid.cast());
            if valid == 0 || path[0] == 0 {
                Err("请选择可写入的本地文件夹。".to_owned())
            } else {
                let len = path.iter().position(|c| *c == 0).unwrap_or(path.len());
                Ok(Some(PathBuf::from(OsString::from_wide(&path[..len]))))
            }
        };
        CoUninitialize();
        selection
    }
    unsafe fn open_example(hwnd: HWND, worldclim: bool) -> Result<(), String> {
        // 先完成选择和副本校验，再替换窗口中的工程。
        let clean = read_form(hwnd)
            .ok()
            .and_then(|p| serde_json::to_vec(&p).ok())
            .is_some_and(|bytes| {
                APP.with(|a| {
                    let s = a.borrow();
                    s.blank_form == bytes && s.output.is_none() && s.ui.project.is_empty()
                })
            });
        if !clean
            && MessageBoxW(
                hwnd,
                wide("打开示例会替换窗口中尚未保存的设置。已有文件会保留。继续打开示例吗？")
                    .as_ptr(),
                wide("打开欧洲冷杉示例").as_ptr(),
                MB_OKCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2,
            ) != IDOK
        {
            return Ok(());
        }
        let local = if worldclim {
            let Some(path) = choose(hwnd, 173).pop() else {
                return Ok(());
            };
            if !path
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case("wc2.1_2.5m_bio_1.tif"))
            {
                return Err("请选择官方原始文件 wc2.1_2.5m_bio_1.tif。".into());
            }
            Some(path.parent().ok_or("无法定位气候图层目录")?.to_path_buf())
        } else {
            None
        };
        let Some(parent) =
            choose_folder(hwnd, "选择保存示例的文件夹，程序会在里面另建一个独立目录。")?
        else {
            return Ok(());
        };
        let file = sdmflow_desktop::example::open_copy(&parent, local.as_deref())
            .map_err(|e| format!("无法创建示例副本。{e}"))?;
        load_files(hwnd, 4, vec![file])?;
        info("示例已就绪，可开始建模");
        Ok(())
    }
    unsafe fn load_files(hwnd: HWND, id: usize, mut files: Vec<PathBuf>) -> Result<(), String> {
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
                let candidate = Project::load_projection(&files[0]).map_err(|e| e.to_string())?;
                if projection::projection_only(&candidate) && !dir.join("audit.json").is_file() {
                    Ok(candidate)
                } else {
                    Project::load(&files[0])
                }
            }
            .map_err(|e| e.to_string())?;
            let independent = projection::projection_only(&p);
            let saved = if files[0]
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("project.json"))
            {
                sdmflow_desktop::project::restore(&dir).map_err(|e| e.to_string())?
            } else {
                None
            };
            let ready = saved.is_some();
            let file_name = files[0]
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            desk::navigate(layout::Page::Data);
            set_form(hwnd, &p);
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.ui.project = if file_name == "project"
                    && p.odmap
                        .get(&1)
                        .is_some_and(|t| t.starts_with("欧洲冷杉 Abies alba · 上奥地利州 · "))
                {
                    if p.odmap[&1].contains("WorldClim") {
                        "欧洲冷杉 · WorldClim"
                    } else {
                        "欧洲冷杉 · CHELSA"
                    }
                    .into()
                } else {
                    file_name
                };
                s.form = p;
                s.result = saved;
                s.output = ready.then_some(dir);
            });
            if ready {
                desk::navigate(layout::Page::Results);
            } else if independent {
                desk::navigate(layout::Page::BatchProjection);
            }
            info(if ready {
                "已恢复上次完成的结果。更改设置后需要重新建模。"
            } else if independent {
                "已载入投影设置。请选择原有训练或重组结果目录。"
            } else {
                "工程已载入，运行前请核对输入和设置。"
            });
        } else if id == 5 {
            let p = read_form(hwnd)?;
            if !projection::projection_only(&p)
                && (p.observations.as_os_str().is_empty()
                    || (p.layers.is_empty() && p.table_columns.is_empty()))
            {
                return Err("请选择记录和环境层。".into());
            }
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&files[0])
                .map_err(|e| e.to_string())?;
            serde_json::to_writer_pretty(file, &p).map_err(|e| e.to_string())?;
            APP.with(|a| {
                a.borrow_mut().ui.project = files[0]
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            });
            info(format!("工程已保存至 {}", files[0].display()));
        } else if id == 8 {
            let key = APP.with(|a| scenario::next_name(&a.borrow().form.scenarios, &files))?;
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.status = format!("已添加投影情景“{key}”。");
                s.form.scenarios.insert(key, files);
                s.result = None;
                s.output = None;
            });
        } else {
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.result = None;
                s.output = None;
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
                    _ => {}
                }
            })
        }

        if id == 1 {
            SetWindowTextW(GetDlgItem(hwnd, 163), wide("").as_ptr());
            desk::navigate(layout::Page::Data);
        }
        if matches!(id, 1 | 2) {
            APP.with(|a| projection::prune(&mut a.borrow_mut()));
        }
        desk::scan(matches!(id, 1 | 4));
        Ok(())
    }
    unsafe fn apply(hwnd: HWND, id: usize) {
        let was_busy = APP.with(|a| a.borrow().task.is_some());
        if let Err(e) = command(hwnd, id) {
            desk::failure(e);
        } else if !was_busy && APP.with(|a| a.borrow().task.is_some()) {
            desk::navigate(layout::Page::Results);
            APP.with(|a| {
                let mut s = a.borrow_mut();
                s.ui.error = false;
                if matches!(id, 48 | 102) {
                    s.status = "正在准备投影…".into();
                }
            });
        } else if matches!(id, 1 | 2 | 4 | 5 | 6 | 7 | 8 | 9 | 51 | 52 | 172 | 173) {
            APP.with(|a| a.borrow_mut().ui.error = false);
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
        let idx = SendMessageW(GetDlgItem(hwnd, 11), CB_GETCURSEL, 0, 0) as usize;
        let (count, undo) = APP.with(|a| {
            let s = a.borrow();
            (s.editor.rules.len(), s.editor.can_undo())
        });
        let response = RESPONSE.get(idx).map_or("presence", |r| r.0);
        for id in (1..=169).chain(171..=projection::LAST) {
            let c = GetDlgItem(hwnd, id);
            if !c.is_null() {
                EnableWindow(
                    c,
                    if matches!(id, 49 | 50 | 104 | 164 | 182 | 187) {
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
                                    164 => path.join("statistics.html").is_file(),
                                    182 => path.join("ensembles/index.html").is_file(),
                                    187 => path.join("projection/index.html").is_file(),
                                    104 => {
                                        s.result.as_ref().is_some_and(|r| r.width != 0)
                                            || path.join("ensembles").is_dir()
                                    }
                                    _ => true,
                                }
                            })) as i32
                    } else if id >= 184 {
                        (!busy && APP.with(|a| projection::allowed(&a.borrow(), id, response)))
                            as i32
                    } else if matches!(id, 96 | 98) {
                        (!busy && count == 0) as i32
                    } else if matches!(id, 179..=181) {
                        (!busy && count > 0) as i32
                    } else if id == 183 {
                        (!busy && undo) as i32
                    } else if id == 178 {
                        (!busy && count < 16) as i32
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
                    } else if id == 157 {
                        1
                    } else if (30..=43).contains(&id) {
                        (!busy
                            && desk::valid(idx, MODELS[id as usize - 30])
                            && (id != 43 || sdmflow_desktop::maxent_runner::installed()))
                            as i32
                    } else if id == 10 {
                        busy as i32
                    } else {
                        (!busy) as i32
                    },
                );
            }
        }
        desk::reflow(hwnd);
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                render::paint(hwnd, dc);
                EndPaint(hwnd, &ps);
            }
            WM_PRINTCLIENT if w != 0 => render::paint(hwnd, w as HDC),
            WM_ERASEBKGND => return 1,
            WM_DRAWITEM if l != 0 => return render::button(hwnd, l),
            WM_CTLCOLORBTN | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                return render::field_colors(w as HDC)
            }
            WM_SIZE => {
                overlay::reset(hwnd);
                desk::reflow(hwnd)
            }
            WM_GETMINMAXINFO if l != 0 => {
                let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as i32;
                let m = &mut *(l as *mut MINMAXINFO);
                m.ptMinTrackSize = POINT {
                    x: desk::px(500, dpi),
                    y: desk::px(390, dpi),
                };
            }
            WM_DPICHANGED if l != 0 => {
                let r = &*(l as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                desk::reflow(hwnd);
            }
            WM_DROPFILES => desk::drop_csv(hwnd, w as _),
            WM_VSCROLL if l == 0 || l as HWND == GetDlgItem(hwnd, 170) => {
                desk::scroll(hwnd, (w & 65535) as i32, (w >> 16) as i32)
            }
            WM_MOUSEWHEEL if APP.with(|a| a.borrow().atlas.is_none()) => {
                desk::scroll(hwnd, -1, (w >> 16) as i16 as i32)
            }
            WM_MOUSEWHEEL | WM_LBUTTONUP | WM_LBUTTONDOWN | WM_MOUSEMOVE
                if APP.with(|a| a.borrow().atlas.is_some()) =>
            {
                maps::on_mouse(hwnd, msg, w, l)
            }
            WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize && w & 65535 == 117 => apply(hwnd, 117),
            WM_COMMAND if w >> 16 == EN_CHANGE as usize && w & 65535 == 118 => protocol::edit(hwnd),
            WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize && w & 65535 == 105 => apply(hwnd, 105),
            WM_COMMAND
                if w >> 16 == CBN_SELCHANGE as usize
                    && matches!(w & 65535, 174 | 176 | 177 | 179) =>
            {
                if !APP.with(|a| a.borrow().task.is_some()) {
                    if w & 65535 == 179 {
                        ensemble::select_rule(hwnd);
                    }
                    desk::reflow(hwnd);
                }
            }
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
                } else if w >> 16 == CBN_SELCHANGE as usize {
                    update(hwnd);
                }
            }
            WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize && w & 65535 == 11 => {
                let idx = SendMessageW(GetDlgItem(hwnd, 11), CB_GETCURSEL, 0, 0) as usize;
                if let Some((response, _)) = RESPONSE.get(idx) {
                    if !ensemble::change_response(hwnd, response) {
                        return 0;
                    }
                    invalidate_results(hwnd);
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
                SendMessageW(GetDlgItem(hwnd, 15), CB_SETCURSEL, 0, 0);
                SetWindowTextW(GetDlgItem(hwnd, 29), wide("").as_ptr());
                for (i, &name) in MODELS.iter().enumerate() {
                    let valid = desk::valid(idx, name);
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
                if desk::poll() {
                    desk::reflow(hwnd);
                }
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
                        s.ui.error = true;
                        match job.join() {
                            Ok(Ok(r)) => {
                                s.ui.error = false;
                                s.result = Some(r);
                                s.status = "已完成，点击任务详情查看保存位置".into();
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
                        desk::navigate(layout::Page::Results);
                    }
                    desk::scan(false);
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
            WM_DESTROY => {
                let f = APP.with(|a| {
                    let mut s = a.borrow_mut();
                    s.ui.active = false;
                    std::mem::take(&mut s.ui.font)
                });
                if !f.is_null() {
                    DeleteObject(f);
                }
                PostQuitMessage(0)
            }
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
        use windows_sys::Win32::UI::HiDpi::*;
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem().max(96) as i32;
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
        let width = desk::px(1440, dpi).min((area.right - area.left - 36).max(desk::px(500, dpi)));
        let height = desk::px(908, dpi).min((area.bottom - area.top - 40).max(desk::px(390, dpi)));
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
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            area.left + (area.right - area.left - width) / 2,
            area.top + (area.bottom - area.top - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            std::process::exit(1)
        }
        controls::create(hwnd, module);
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
            for id in [150, 151, 152, 153, 154, 155, 156, 157, 158, 161, 162, 164] {
                assert!(
                    !GetDlgItem(hwnd, id).is_null(),
                    "Missing workstation action {id}"
                );
            }
            for (nav, expected) in [
                (150, 1),
                (151, 12),
                (152, 30),
                (153, 8),
                (154, 110),
                (150, 11),
            ] {
                SendMessageW(hwnd, WM_COMMAND, nav, 0);
                assert_ne!(
                    GetWindowLongW(GetDlgItem(hwnd, expected), GWL_STYLE) as u32 & WS_VISIBLE,
                    0,
                    "{nav} must show {expected}"
                );
            }
            assert!(!GetDlgItem(hwnd, 171).is_null());
            SendMessageW(hwnd, WM_COMMAND, 171, 0);
            assert_ne!(
                GetWindowLongW(GetDlgItem(hwnd, 172), GWL_STYLE) as u32 & WS_VISIBLE,
                0
            );
            assert_ne!(
                GetWindowLongW(GetDlgItem(hwnd, 173), GWL_STYLE) as u32 & WS_VISIBLE,
                0
            );
            SendMessageW(hwnd, WM_COMMAND, 165, 0);
            assert_eq!(APP.with(|a| a.borrow().ui.page), layout::Page::Data);
            SendMessageW(hwnd, WM_COMMAND, 169, 0);
            assert_eq!(desk::text(hwnd, 169), "浅色外观");
            SendMessageW(hwnd, WM_COMMAND, 169, 0);
            assert_eq!(desk::text(hwnd, 169), "深色外观");
            for id in [118, 163] {
                assert_eq!(
                    GetWindowLongW(GetDlgItem(hwnd, id), GWL_STYLE) as u32
                        & (WS_VSCROLL | WS_HSCROLL),
                    0,
                    "multiline editor {id} must have no permanent system bars"
                );
            }
            SendMessageW(hwnd, WM_COMMAND, 54, 0);
            let bar = GetDlgItem(hwnd, 170);
            assert!(!bar.is_null());
            let dc = GetDC(hwnd);
            let mem = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, 128, 2500);
            let prev = SelectObject(mem, bitmap);
            let sample = || {
                let mut area = RECT::default();
                GetClientRect(bar, &mut area);
                SendMessageW(bar, WM_PRINTCLIENT, mem as usize, PRF_CLIENT as isize);
                let mut colors = std::collections::HashSet::new();
                for y in (0..area.bottom.min(2500)).step_by(7) {
                    colors.insert(GetPixel(mem, area.right / 2, y));
                }
                colors.len()
            };
            assert_eq!(sample(), 1, "idle scrollbar must disappear");
            SendMessageW(hwnd, WM_VSCROLL, SB_LINEDOWN as usize, bar as isize);
            assert!(sample() > 1, "scroll must reveal thumb");
            SendMessageW(hwnd, WM_COMMAND, 150, 0);
            SelectObject(mem, prev);
            DeleteObject(bitmap);
            DeleteDC(mem);
            ReleaseDC(hwnd, dc);
            let original = read_form(hwnd).unwrap();
            assert_eq!(original.alignment, "strict");
            assert_eq!(original.member_source, "full");
            #[cfg(test)]
            ensemble::exercise_window(hwnd, &original);
            #[cfg(test)]
            scenario::exercise_window(hwnd, &original);
            #[cfg(test)]
            projection::exercise_window(hwnd, &original);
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
            let next = temp.path().join("next.json");
            let mut other = prepared.clone();
            other.seed = 1447;
            other.odmap.insert(1, "Next sample".into());
            std::fs::write(&next, serde_json::to_vec_pretty(&other).unwrap()).unwrap();
            for stale in [
                layout::Page::Config,
                layout::Page::Preview,
                layout::Page::Report,
            ] {
                desk::navigate(stale);
                SetWindowTextW(
                    GetDlgItem(hwnd, 163),
                    wide("sensitive first sample").as_ptr(),
                );
                load_files(hwnd, 4, vec![next.clone()]).unwrap();
                assert_eq!(APP.with(|a| a.borrow().ui.page), layout::Page::Data);
                assert_eq!(desk::text(hwnd, 163), "");
                assert_eq!(desk::text(hwnd, 118), "Next sample");
                SendMessageW(hwnd, WM_COMMAND, 116, 0);
                let edit = GetDlgItem(hwnd, 118);
                SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, -1);
                SendMessageW(
                    edit,
                    windows_sys::Win32::UI::Controls::EM_REPLACESEL,
                    1,
                    wide("Next sample (edited)").as_ptr() as isize,
                );
                assert_eq!(read_form(hwnd).unwrap().odmap[&1], "Next sample (edited)");
                desk::navigate(layout::Page::Data);
            }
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

            return;
        }
        ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if !desk::key(hwnd, &msg) && IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
