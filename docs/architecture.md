# Sdmflow 桌面架构

本文描述 Sdmflow 0.24.0 的 Rust 桌面应用。历史命令行原型单独保留在文末。

## 投影与变化分析

[投影入口](../crates/sdmflow-desktop/src/project/projection.rs)供训练、分组重组、单模型重载及批量投影使用。环境层按训练变量名匹配。已有预测栈按成员编号或模型名读取，使用归档的组合方法，跳过模型预测和环境范围计算。独立批次的输入和结果使用不同目录。

- [batch.rs](../crates/sdmflow-desktop/src/project/projection/batch.rs) 从 catalog.json、runs.json 和 ensembles/index.json 构造已保存成员清单。用户输入的编号只能匹配清单。读取任务前校验工程、归档和输出清单，发布前再比较源文件摘要。单独的分折或全量成员返回本身预测。
- [thresholds.rs](../crates/sdmflow-desktop/src/project/projection/thresholds.rs) 从全量训练行、折内训练行或组的共同训练行标定。批次优先读取已有的训练阈值，旧版用可核验的训练记录重建。独立二值与过滤列复用同一组阈值。栅格按行读写，表格用临时文件替换。
- [ranges.rs](../crates/sdmflow-desktop/src/project/projection/ranges.rs) 按两个有序情景的共同有效像元计算变化和面积，分别输出逐项 JSON、GeoTIFF 与汇总 CSV/HTML。归档、子任务和报告间使用相对链接。基础集成与所选组分别记录，不能从组名推断所用的拟合。
- [窗口交互](../crates/sdmflow-desktop/src/native/projection.rs)管理两个独立指标列表、方向选择、批量成员与已有栈。工作线程完成后显示新结果入口。UI 和 CLI 共同调用 project_batch。

## 应用边界

- [sdmflow-desktop](../crates/sdmflow-desktop/src/main.rs) 提供 Win32 中文界面和同一可执行文件的批处理入口。界面把工程交给后台任务，用进度对象接收状态和取消请求。批处理入口包括数据核查、建模、重组、投影、迁移与恢复。
- [工程管理](../crates/sdmflow-desktop/src/project.rs) 负责读取工程、验证配置、抽样、分折、候选选择、拟合调度与结果发布。默认串行。可设置原生拟合任务并行上限，窗口线程不执行模型训练。
- [sdmflow-engine](../crates/sdmflow-engine/src/lib.rs) 提供设计矩阵、模型训练、预测、评分、校准和集成。树模型的森林、梯度提升和直方图分裂实现位于 [trees](../crates/sdmflow-engine/src/trees)。MAXENT 通过 [独立运行器](../crates/sdmflow-desktop/src/maxent_runner.rs) 使用配套组件。
- [旧 CLI](../crates/sdmflow-cli) 保留用于历史迁移和测试。旧 CLI 中的 MAXENT 限制不适用于安装完整组件的桌面程序。R、Python 脚本承担对照验证或打包任务。软件的数据接口以 CSV、GeoTIFF 和原生 JSON 工程为主，不计划增加 RData 或 R 自定义函数运行环境。

## Windows 工作台

- [controls.rs](../crates/sdmflow-desktop/src/native/controls.rs) 按原编号创建 144 个控件。页面切换复用相同控件和字段。五页导航使用 150 至 154，检查器使用 155 和 166。地图单独保存视图和鼠标交互状态。
- [layout.rs](../crates/sdmflow-desktop/src/native/layout.rs) 输出逻辑像素坐标、裁切范围和滚动上限。[desk.rs](../crates/sdmflow-desktop/src/native/desk.rs) 负责窗口尺寸、键盘、滚动、CSV 预读与只读详情。窗口过窄时收起检查器并将导航移到顶部。切换工程后丢弃上份记录的预读通道和文本，重新载入 ODMAP 编辑字段。
- [render.rs](../crates/sdmflow-desktop/src/native/render.rs) 使用 Win32 GDI 绘制窗口、图标、等高线和按钮。原生复选框与下拉列表保留系统输入行为。预览图取自本次运行的 Summary，深浅外观不会改写输出图层或系统设置。
- [主窗口](../crates/sdmflow-desktop/src/main.rs) 继续使用原来的 Project、Progress 和后台任务。UI 和命令行共享数据核查、拟合、重组和投影入口。单独读取指标只显示选定文件的折外评分，不挂载结果目录，不改当前模型。
- [设计原型](../design/desktop/README.md) 用于对照交互与布局。安装器不包含网页运行时，界面不需要本地服务或浏览器。离线 HTML 报告仍可通过系统浏览器查看。

### 滚动与视图

[overlay.rs](../crates/sdmflow-desktop/src/native/overlay.rs) 管理主表单、两类多行编辑框和下拉列表的滚动提示。主表单保留 Win32 的控件编号 170 和滚动范围接口。滑块按控件可见高度、总内容长度和当前偏移绘制。拖动区域宽 14 个逻辑像素，滑块常规宽 5，悬停或拖动宽 8。停止操作后只刷新窄条区域，淡出完毕即停止定时器。弹出列表可能已持有鼠标捕获，滑块只释放自己取得的捕获。

[maps.rs](../crates/sdmflow-desktop/src/native/maps.rs) 分开计算工具栏、图例和地图可用面积。地图按比例取样，单帧不超过 200 万个显示像素。平移、缩放及像元查询使用同一显示矩形。深浅主题只改变界面配色。

[figures.rs](../crates/sdmflow-desktop/src/project/figures.rs) 为新生成的本地报告提供共享 CSS。数据核查、批量、统计和双变量报告共用窄屏样式和浏览器深色偏好。原生窗口的外观切换不改浏览器设置。

### 教学工程与数据边界

[example.rs](../crates/sdmflow-desktop/src/example.rs) 在编译期嵌入固定文件清单。用户选择可写父目录后，程序新建独立目录，验证各文件 SHA-256 和工程配置，再切换窗口。命令行导出拒绝已存在的目标。所有工程使用相对输入路径，整目录移动后仍可打开。

[worldclim.rs](../crates/sdmflow-desktop/src/example/worldclim.rs) 只从用户本地指定的源目录读取标准版本的三张原始图层。导入模板保存州界和点位，不含 WorldClim 气候值。程序核对输入版本，逐行读取窗口，应用州界掩膜，再写出单波段 GeoTIFF。两种练习共用普通工程的核查、训练、报告、地图和结果恢复逻辑。

## 数据与集成核验

[gdal_scale.rs](../crates/sdmflow-desktop/src/gdal_scale.rs) 在单波段解码后、重采样前应用 GDAL 波段缩放。NoData 先按存储类型识别。使用 roxmltree 解析受限的元数据，关闭 DTD，限制 XML 大小和节点数。外置缩放提示用户先转换。[thinning.rs](../crates/sdmflow-desktop/src/project/thinning.rs) 用单位球三维网格寻找候选，最后仍用大圆距离和原输入顺序决定保留点。

[blends.rs](../crates/sdmflow-desktop/src/project/blends.rs) 按指标、方法、分组生成集成，保持根目录基础结果。相同全量文件只计入一次大小。每个组保留实际投票阈值、主方法权重与加权伴随图的权重。[ensemble_review.rs](../crates/sdmflow-desktop/src/project/ensemble_review.rs) 使用保存的训练样本和成员预测复算分区成绩，单独输出索引、组报告和原始表格。界面读写位于 [native/ensemble.rs](../crates/sdmflow-desktop/src/native/ensemble.rs)。

[convergence.rs](../crates/sdmflow-desktop/src/project/convergence.rs) 将 MAXNET 停止状态写入拟合详情、分组和批次报告。[portable.rs](../crates/sdmflow-desktop/src/project/portable.rs) 重定位根、批次、折及集成工程的输入，从最深目录向上重建校验清单。读取旧迁移包时以外层清单核实嵌套工程的归属。

## 拟合与统计

[training.rs](../crates/sdmflow-desktop/src/project/training.rs) 构造各算法的交叉验证折和全数据拟合任务，在外层训练数据中选择参数。[execution.rs](../crates/sdmflow-desktop/src/project/execution.rs) 限制同一任务内的并发数。每次拟合使用独立的模型和随机流，完成后按任务索引归档。MAXENT 单独运行，背景组和交叉验证重复依次调度。缓存键排除并行数，保留源文件、版本、建模设置和输入摘要。

Windows x64 GNU 的主线程与工作线程可能使用不同的 x87 精度。计算入口和工作线程在作用域内统一精度并在退出时恢复原控制字。构建的逐文件复核由 [benchmark_fits.py](../validation/benchmark_fits.py) 执行。

[analysis.rs](../crates/sdmflow-engine/src/analysis.rs) 提供指标定义和置换计算。[statistics.rs](../crates/sdmflow-desktop/src/project/statistics.rs) 生成明细，按数据分区、评分口径和任务分组汇总。长序列通过[临时文件](../crates/sdmflow-desktop/src/project/statistics/aggregate.rs)分批处理。报告不参与调参或成员筛选。

## 一次建模的数据流

1. [栅格读取](../crates/sdmflow-desktop/src/lib.rs)和[坐标转换](../crates/sdmflow-desktop/src/crs.rs)确定目标网格。表格数据走 [table.rs](../crates/sdmflow-desktop/src/project/table.rs)。[数据核查](../crates/sdmflow-desktop/src/project/prepare.rs)可以独立导出样本、分折和核查报告。
2. 外层验证折确定后，只在训练子集内比较候选参数。默认手动输入。参考参数用于配对检查，Bigboss 映射仅供复核旧工程。物种专用建议参数须另用该物种数据训练和独立验证。
3. [参数记录](../crates/sdmflow-desktop/src/project/settings.rs)保存候选入选时的设置。[归档](../crates/sdmflow-desktop/src/project/archive.rs)区分调参前参数、各折拟合和全数据拟合。命中缓存时读取原候选选择记录。
4. 模型可重载、重组和投影。重载比较只读取经原清单核验的基准图。折模型没有基准图。重组时按实际变量顺序记录摘要。完成输出校验后，程序把临时目录重命名为最终目录。输入重定位走 [portable.rs](../crates/sdmflow-desktop/src/project/portable.rs)，仅接受与历史摘要一致的备份。

## 缓存失效

[build.rs](../crates/sdmflow-desktop/build.rs) 递归枚举桌面与引擎源码，并纳入构建脚本、两个包及工作区清单和锁文件。应用将路径、内容、工程配置、输入摘要和版本号共同用于续跑缓存键。旧缓存不会被自动覆盖。该策略偏保守，界面代码变化也会让训练缓存失效。

<details>
<summary>旧 CLI 原型架构，仅供追溯</summary>

## 1. 整体架构（分层视图）

```
┌─────────────────────────────────────────────────────────────────────┐
│                         用户交互层 (M8)                              │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────────────────┐  │
│  │  shell.rs    │  │  main.rs     │  │  自然语言解析              │  │
│  │  (REPL)      │  │  (CLI args)  │  │  (关键词→命令映射)        │  │
│  └──────┬───────┘  └──────┬───────┘  └──────────────┬───────────┘  │
│         │                 │                          │              │
│         └─────────────────┼──────────────────────────┘              │
│                           │                                         │
├───────────────────────────┼─────────────────────────────────────────┤
│                     命令调度层                                       │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐ │
│  │import_cmd│ │export_cmd│ │ cmd_doctor│ │ cmd_clean│ │cmd_shell │ │
│  └────┬─────┘ └────┬─────┘ └────┬─────┘ └────┬─────┘ └────┬─────┘ │
│       │            │            │            │            │         │
├───────┼────────────┼────────────┼────────────┼────────────┼─────────┤
│                    核心业务层                                         │
│       │            │            │            │            │         │
│  ┌────▼─────┐ ┌────▼─────┐ ┌───▼────┐ ┌────▼─────┐ ┌────▼─────┐  │
│  │ scanner  │ │ ensemble │ │ doctor │ │ cleaning │ │ workflow │  │
│  │ manifest │ │projection│ │ guard  │ │ thinning │ │  (状态)  │  │
│  │ inspector│ │  engine  │ │ tools  │ │    odmap │ │          │  │
│  └────┬─────┘ └────┬─────┘ └───┬────┘ └────┬─────┘ └────┬─────┘  │
│       │            │            │            │            │         │
├───────┼────────────┼────────────┼────────────┼────────────┼─────────┤
│                    模型层 (M5/M6)                                    │
│       │            │            │            │            │         │
│  ┌────▼────────────▼────────────▼────────────▼────────────▼─────┐  │
│  │                    model_trait.rs (SdmModel)                  │  │
│  │  ┌─────┐ ┌─────┐ ┌─────┐ ┌────────┐ ┌─────┐ ┌────────┐    │  │
│  │  │ GLM │ │ CTA │ │  RF │ │XGBoost │ │ ANN │ │ MAXENT │    │  │
│  │  └─────┘ └─────┘ └─────┘ └────────┘ └─────┘ └────────┘    │  │
│  │  ┌─────────────┐ ┌─────────────┐ ┌─────────────────────┐   │  │
│  │  │ model_runner│ │   tuning    │ │    ensemble         │   │  │
│  │  │ (CV×PA训练) │ │ (超参搜索)  │ │ (8种集成方法)       │   │  │
│  │  └─────────────┘ └─────────────┘ └─────────────────────┘   │  │
│  └─────────────────────────────────────────────────────────────┘  │
│                                                                    │
├────────────────────────────────────────────────────────────────────┤
│                    数据验证层 (M4)                                   │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────────────┐    │
│  │     cv.rs    │  │    pa.rs     │  │  checkpoint.rs       │    │
│  │ 空间交叉验证 │  │ 背景采样     │  │  任务检查点          │    │
│  │ · Cluster    │  │ · Random     │  │  · save/load         │    │
│  │ · Spatial    │  │ · Disk       │  │  · resume            │    │
│  │ · Buffer LOO │  │ · Stratified │  │                      │    │
│  │ · NNDM       │  │              │  │                      │    │
│  └──────────────┘  └──────────────┘  └──────────────────────┘    │
│                                                                    │
├────────────────────────────────────────────────────────────────────┤
│                    基础设施层 (M0/M2)                                │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐             │
│  │ manifest │ │  doctor  │ │  guard   │ │  report  │             │
│  │ (schema) │ │ (系统)   │ │ (资源)   │ │ (ODMAP)  │             │
│  └──────────┘ └──────────┘ └──────────┘ └──────────┘             │
│                                                                    │
├────────────────────────────────────────────────────────────────────┤
│                    外部接口层                                        │
│  ┌──────────────────────┐  ┌──────────────────────────────────┐   │
│  │ Python Workers       │  │ QGIS Integration                 │   │
│  │ · csv_inspector      │  │ · qgis_provider.py               │   │
│  │ · raster_inspector   │  │ · map_generator.py               │   │
│  │ · vector_inspector   │  │ · QML styles                     │   │
│  │ · maxent_inspector   │  │                                  │   │
│  │ · worker.py          │  │                                  │   │
│  └──────────────────────┘  └──────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────────┘
```

## 2. 数据流（工作流管线）

```
                              ┌─────────────────────────────┐
                              │      用户输入                │
                              │  "import E:\data\species"   │
                              └──────────────┬──────────────┘
                                             │
                                             ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ① IMPORT (M1)                                                       │
│                                                                     │
│  shell.rs ──▶ import_cmd.rs ──▶ scanner.rs ──▶ manifest.rs          │
│                    │                │               │                │
│                    │                │               ▼                │
│                    │                │         dataset-manifest.yaml  │
│                    │                │                                │
│                    │                ▼                                │
│                    │         inspector.rs ──▶ Python workers         │
│                    │                │         · csv_inspector        │
│                    │                │         · raster_inspector     │
│                    │                │         · vector_inspector     │
│                    │                ▼                                │
│                    │         SHA-256 + 角色识别 + 元数据提取          │
│                    ▼                                                │
│             workflow.rs: update_after_import()                       │
│                    │                                                │
│                    ▼                                                │
│             prompt_seed() ←── 用户设置全局随机种子                    │
└─────────────────────────────────────┬───────────────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ② CLEAN (M3)                                                        │
│                                                                     │
│  shell.rs ──▶ cleaning.rs ──▶ thinning.rs                          │
│                    │               │                                 │
│                    │               ▼                                 │
│                    │         · 坐标校验 (NaN/range/zero)             │
│                    │         · 重复检测 (6位精度去重)                │
│                    │         · Study area 越界检测                   │
│                    │         · 距离稀疏化 (haversine)               │
│                    │         · 网格稀疏化                            │
│                    ▼                                                │
│             odmap.rs: ODMAP 审计表                                   │
│                    │                                                │
│                    ▼                                                │
│             workflow.rs: update_after_clean()                       │
│             输出: cleaned.csv + cleaned.odmap.yaml                  │
└─────────────────────────────────────┬───────────────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ③ CV/PA CONFIG (M4)                                                 │
│                                                                     │
│  shell.rs ──▶ cv.rs ──────────────▶ pa.rs                          │
│                  │                     │                             │
│                  ▼                     ▼                             │
│         空间交叉验证              背景采样                            │
│         · Cluster Spatial        · Random                           │
│         · Cluster Environ.       · Disk (buffer)                    │
│         · Spatial Block          · Spatial Stratified               │
│         · Buffer LOO                                              │
│         · NNDM                                                     │
│         · 变异函数估算                                              │
│         · k-means 聚类                                              │
│         · 空间泄漏检测                                              │
│                  │                     │                             │
│                  └──────────┬──────────┘                             │
│                             ▼                                       │
│                      checkpoint.rs                                  │
│                      (CV fold 检查点)                               │
│                             │                                       │
│                             ▼                                       │
│                      workflow.rs: update_after_cv()                 │
│                      输出: cv_blocks.geojson + background.csv       │
└─────────────────────────────────────┬───────────────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ④ TRAIN (M5)  +  TUNE (M5.5)                                       │
│                                                                     │
│  shell.rs ──▶ tuning.rs ──▶ model_runner.rs ──▶ model_trait.rs     │
│                    │               │                    │            │
│                    │               │         ┌──────────┴──────────┐│
│                    ▼               │         │     6 个模型        ││
│             超参调优               │         │                     ││
│             · 参数空间定义         │         │  ┌─────┐ ┌─────┐   ││
│             · Grid Search         │         │  │ GLM │ │ CTA │   ││
│             · Random Search       │         │  │IRLS │ │Gini │   ││
│             · 子集采样             │         │  └─────┘ └─────┘   ││
│             · 结构化输出           │         │  ┌─────┐ ┌──────┐  ││
│                    │               │         │  │  RF │ │XGBoost│ ││
│                    └───────────────┼────────▶│  │bag  │ │ grad │ ││
│                                    │         │  └─────┘ └──────┘  ││
│                                    │         │  ┌─────┐ ┌─────┐   ││
│                                    │         │  │ ANN │ │MAXENT│  ││
│                                    │         │  │back │ │ java │  ││
│                                    │         │  └─────┘ └─────┘   ││
│                                    │         └─────────────────────││
│                                    │                               │
│                                    ▼                               │
│                             model_runner.rs                        │
│                             · CV fold × PA repetition              │
│                             · 训练/预测/评估                       │
│                             · AUC/TSS/Kappa/Sensitivity            │
│                                    │                               │
│                                    ▼                               │
│                             workflow.rs: update_after_train()      │
└─────────────────────────────────────┬───────────────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ⑤ ENSEMBLE (M6)                                                     │
│                                                                     │
│  shell.rs ──▶ ensemble.rs                                           │
│                    │                                                 │
│                    ▼                                                 │
│             8 种集成方法                                             │
│             ┌─────────────────────────────────────────────┐         │
│             │ EMmean    EMmedian   EMwmean   EMca         │         │
│             │ EMcv      EMci      EMmode    EMfreq        │         │
│             └─────────────────────────────────────────────┘         │
│                    │                                                 │
│                    ▼                                                 │
│             · 概率集成                                               │
│             · 二值化 (threshold)                                     │
│             · 不确定性度量 (CV/CI)                                   │
│             · 指标过滤器                                             │
│                    │                                                 │
│                    ▼                                                 │
│             workflow.rs: update_after_ensemble()                    │
│             输出: ensemble_predictions.csv + uncertainty.csv        │
└─────────────────────────────────────┬───────────────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ⑥ PROJECTION (M6)                                                   │
│                                                                     │
│  shell.rs ──▶ projection_engine.rs ──▶ projection.rs               │
│                    │                        │                        │
│                    ▼                        ▼                        │
│             4 种投影场景              栅格分块处理                    │
│             ┌─────────────────┐      · chunk 生成                   │
│             │ 1. 当前→区域    │      · 地理坐标转换                  │
│             │ 2. 当前→全球    │      · 可恢复检查点                  │
│             │ 3. 未来→区域    │      · 内存估算                     │
│             │ 4. 古气候→区域  │                                     │
│             └─────────────────┘                                     │
│                    │                                                 │
│                    ▼                                                 │
│             预定义区域 (8个)        预定义气候 (4个)                  │
│             · Global               · WorldClim Current              │
│             · China                · SSP126 2041-2060               │
│             · Asia                 · SSP245 2041-2060               │
│             · Europe               · SSP585 2041-2060               │
│             · Africa                                               │
│             · N/S America                                           │
│             · Oceania                                               │
│                    │                                                 │
│                    ▼                                                 │
│             MESS / ExDet 诊断                                       │
│             · 多变量环境相似度                                       │
│             · 外推检测                                               │
│             · 质心偏移计算                                           │
│                    │                                                 │
│                    ▼                                                 │
│             workflow.rs: update_after_projection()                  │
│             输出: projection_*.tif + mess_*.tif                     │
└─────────────────────────────────────┬───────────────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ⑦ EXPORT & REPORT (M4.5/M7)                                         │
│                                                                     │
│  shell.rs ──▶ export_cmd.rs ──▶ report.rs                          │
│                    │               │                                 │
│                    ▼               ▼                                 │
│             导出文件            ODMAP 报告                           │
│             · CSV               · HTML (CSS样式)                    │
│             · GeoJSON           · Markdown (表格)                   │
│             · SHP               · JSON (结构化)                     │
│             · QML 样式          · CSV (分析用)                      │
│                    │                                                 │
│                    ▼                                                 │
│             map_generator.py ──▶ QGIS 渲染                          │
│             · 全球存在点地图                                         │
│             · 存在点 + M 地图                                        │
│             · CV 分块地图                                            │
│             · 每块背景点地图                                         │
│                    │                                                 │
│                    ▼                                                 │
│             qgis_provider.py ──▶ QGIS Processing                   │
│             · import / clean / doctor 算法                          │
│             · 可在图形模型器中使用                                   │
└─────────────────────────────────────────────────────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────┐
│ ⑧ WORKFLOW STATE (M7.5)                                             │
│                                                                     │
│  workflow.rs                                                        │
│  ┌─────────────────────────────────────────────────────────────┐   │
│  │                    workflow_state.yaml                       │   │
│  │                                                             │   │
│  │  schemaVersion: 1.0.0                                       │   │
│  │  species: Tuta absoluta                                     │   │
│  │  globalSeed: 42                                             │   │
│  │  currentStage: PROJECTED                                    │   │
│  │                                                             │   │
│  │  occurrence:    ←── ① import + ② clean 写入                │   │
│  │    totalRecords: 1035                                       │   │
│  │    recordsAfterCleaning: 618                                │   │
│  │    recordsAfterThinning: 222                                │   │
│  │                                                             │   │
│  │  design:        ←── ③ cv/pa 写入                           │   │
│  │    cvStrategy: ClusterSpatial                               │   │
│  │    cvFolds: 5                                               │   │
│  │    paStrategy: Random                                       │   │
│  │                                                             │   │
│  │  model:         ←── ④ train + ⑤ ensemble 写入              │   │
│  │    models:                                                  │   │
│  │      - name: RF                                             │   │
│  │        meanAuc: 0.88                                        │   │
│  │    ensembleMethod: EMwmean                                  │   │
│  │                                                             │   │
│  │  projection:    ←── ⑥ projection 写入                      │   │
│  │    futureScenarios:                                         │   │
│  │      - scenario: SSP245                                     │   │
│  │        suitableAreaKm2: 1500000                             │   │
│  └─────────────────────────────────────────────────────────────┘   │
│                                                                     │
│  关键函数:                                                          │
│  · load_or_create()    ← 断点续传                                  │
│  · state_to_odmap()    ← 任意时刻生成 ODMAP 审计                   │
│  · print_progress()    ← 可视化进度 (✓ → ○)                       │
└─────────────────────────────────────────────────────────────────────┘
```

## 3. 模块依赖关系图

```
main.rs
  │
  ├── shell.rs ──────────────────────────────────────────────────────┐
  │     │                                                             │
  │     ├── workflow.rs ◄─────────────────────────────────────────────┤
  │     │     │                                                       │
  │     │     ├── odmap.rs                                           │
  │     │     └── chrono                                             │
  │     │                                                             │
  │     ├── scanner.rs ──┐                                           │
  │     │     │          │                                           │
  │     │     │          ├── manifest.rs                             │
  │     │     │          └── walkdir, sha2                           │
  │     │     │                                                       │
  │     │     ├── cleaning.rs                                        │
  │     │     │     └── csv                                          │
  │     │     │                                                       │
  │     │     ├── thinning.rs                                        │
  │     │     │                                                       │
  │     │     ├── cv.rs ◄────────────────────────────────────────────┤
  │     │     │     ├── pa.rs                                        │
  │     │     │     └── checkpoint.rs                                │
  │     │     │                                                       │
  │     │     ├── model_trait.rs ◄───────────────────────────────────┤
  │     │     │     │                                                 │
  │     │     │     ├── model_glm.rs                                 │
  │     │     │     ├── model_cta.rs                                 │
  │     │     │     ├── model_rf.rs ──▶ model_cta.rs (共享 TreeNode)│
  │     │     │     ├── model_xgboost.rs                            │
  │     │     │     ├── model_ann.rs                                 │
  │     │     │     └── model_maxent.rs                              │
  │     │     │                                                       │
  │     │     ├── model_runner.rs                                    │
  │     │     │     ├── cv.rs                                        │
  │     │     │     ├── pa.rs                                        │
  │     │     │     ├── model_trait.rs                               │
  │     │     │     └── checkpoint.rs                                │
  │     │     │                                                       │
  │     │     ├── tuning.rs                                          │
  │     │     │                                                       │
  │     │     ├── ensemble.rs                                        │
  │     │     │                                                       │
  │     │     ├── projection.rs                                      │
  │     │     │                                                       │
  │     │     ├── projection_engine.rs                               │
  │     │     │                                                       │
  │     │     ├── doctor.rs                                          │
  │     │     │                                                       │
  │     │     ├── guard.rs                                           │
  │     │     │                                                       │
  │     │     └── report.rs                                          │
  │     │                                                             │
  │     └── inspector.rs ──▶ Python workers (JSON-lines IPC)         │
  │           │                                                       │
  │           ├── worker.py                                          │
  │           ├── csv_inspector.py                                   │
  │           ├── raster_inspector.py (GDAL)                        │
  │           ├── vector_inspector.py (pyogrio)                     │
  │           ├── maxent_inspector.py                               │
  │           ├── map_generator.py (QGIS)                           │
  │           └── qgis_provider.py (QGIS Processing)                │
  │                                                                   │
  └───────────────────────────────────────────────────────────────────┘
```

## 4. 数据类型流转

```
OccurrenceRecord ─────────────────────────────────────────────────────┐
  │ species, longitude, latitude                                      │
  │                                                                   │
  ├─▶ cleaning.rs ──▶ (cleaned) Vec<OccurrenceRecord>                │
  │                                                                   │
  ├─▶ thinning.rs ──▶ ThinRecord ──▶ (thinned) Vec<OccurrenceRecord>│
  │                                                                   │
  ├─▶ cv.rs ──▶ CvRecord ──▶ Vec<FoldAssignment>                    │
  │                 │              │                                   │
  │                 │              └─▶ fold_id: u32                   │
  │                 │                   │                              │
  │                 ▼                   ▼                              │
  │         pa.rs ──▶ StudyAreaExtent ──▶ Vec<BackgroundPoint>       │
  │                                   │                               │
  │                                   │ longitude, latitude, weight   │
  ▼                                   ▼                               │
TrainingData ◄───────────────────────┘                                │
  │ features: Vec<Vec<f64>>                                           │
  │ labels: Vec<f64>  (1.0=presence, 0.0=background)                 │
  │ weights: Option<Vec<f64>>                                         │
  │ variable_names: Vec<String>                                       │
  │ fold_ids: Option<Vec<u32>>                                        │
  │                                                                   │
  ├─▶ model_trait.rs ──▶ SdmModel::train() ──▶ SdmModel::predict()  │
  │                       │                              │            │
  │                       ▼                              ▼            │
  │               EvalMetrics                      Prediction        │
  │               · auc                            · probability     │
  │               · tss                            · binary          │
  │               · kappa                                               │
  │               · sensitivity                                        │
  │               · variable_importance                                │
  │                                                                   │
  ├─▶ ensemble.rs ──▶ EnsembleResult                                 │
  │                    · probability (集成概率)                        │
  │                    · binary (二值化)                               │
  │                    · uncertainty (不确定性)                        │
  │                                                                   │
  ├─▶ projection_engine.rs ──▶ ProjectionResult                      │
  │                              · output_path                        │
  │                              · suitable_area_km2                  │
  │                              · mean_probability                   │
  │                              · mess_path                          │
  │                                                                   │
  └─▶ workflow.rs ──▶ WorkflowState ──▶ workflow_state.yaml          │
                       │                                              │
                       ▼                                              │
                 state_to_odmap() ──▶ OdmapAudit                    │
                                        │                             │
                                        ▼                             │
                              report.rs ──▶ HTML/MD/JSON/CSV         │
```

## 5. 外部依赖关系

```
sdmflow (Rust)
  │
  ├── Rust crates
  │     ├── serde / serde_json / serde_yaml  (序列化)
  │     ├── csv                                (CSV 读写)
  │     ├── walkdir                            (目录遍历)
  │     ├── sha2                               (SHA-256)
  │     ├── chrono                             (时间)
  │     ├── uuid                               (ID 生成)
  │     └── glob                               (通配符)
  │
  ├── Python (.venv)
  │     ├── pandas, numpy                      (数据处理)
  │     ├── shapely, pyproj, geopandas         (空间数据)
  │     ├── pyogrio                            (矢量 I/O)
  │     ├── GDAL (via QGIS)                    (栅格 I/O)
  │     ├── pydantic                           (数据校验)
  │     ├── PyYAML                             (YAML)
  │     ├── rich                               (终端美化)
  │     └── tqdm                               (进度条)
  │
  ├── QGIS (D:\QGIS)
  │     ├── GDAL 3.12.4                        (栅格处理)
  │     ├── QGIS Python                        (PyQGIS)
  │     ├── Processing Provider                (图形模型器)
  │     └── QML 样式                           (地图渲染)
  │
  ├── Java (系统 PATH)
  │     ├── OpenJDK 11                         (运行环境)
  │     └── maxent.jar                         (MAXENT 模型)
  │
  └── NVIDIA
        ├── RTX 5070 12GB                      (GPU)
        └── CUDA 13.1                          (待启用)
```

## 6. 工作流状态机

```
                    ┌──────────────┐
                    │ Initialized  │
                    └──────┬───────┘
                           │ /import
                           ▼
                    ┌──────────────┐
              ┌─────│   Imported   │
              │     └──────┬───────┘
              │            │ /seed (设置全局种子)
              │            ▼
              │     ┌──────────────┐
              │     │  SeedSet     │ (隐式状态)
              │     └──────┬───────┘
              │            │ /clean
              │            ▼
              │     ┌──────────────┐
              │     │   Cleaned    │
              │     └──────┬───────┘
              │            │ /cv
              │            ▼
              │     ┌──────────────┐
              │     │ CvConfigured │
              │     └──────┬───────┘
              │            │ /train
              │            ▼
              │     ┌──────────────┐
              │     │ ModelTrained │
              │     └──────┬───────┘
              │            │ /ensemble
              │            ▼
              │     ┌─────────────────┐
              │     │ EnsembleComplete │
              │     └──────┬──────────┘
              │            │ /project
              │            ▼
              │     ┌──────────────┐
              │     │  Projected   │
              │     └──────┬───────┘
              │            │ /export + /report
              │            ▼
              │     ┌──────────────────┐
              │     │ ReportGenerated  │
              │     └──────────────────┘
              │
              │ (任意阶段可回退)
              │ /import → Imported
              │ /clean  → Cleaned
              └──────────────────────────
```

</details>
