# sdmflow — 软件架构拓扑图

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
