# biomod2 对照接口清单

当前主线请查阅 [0.29 实现与边界](methods-0.29.md) 和 [0.29 接口逐项映射](../validation/v029/interfaces.csv)。下列条目保留早期审计时的记录。

基于锁定提交的 [NAMESPACE](https://github.com/biomodhub/biomod2/blob/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6/NAMESPACE) 和 [弃用接口清单](https://github.com/biomodhub/biomod2/blob/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6/man/biomod2-deprecated.Rd) 逐项归类。共有 60 个函数导出、37 个方法导出和 34 个类导出。去重后共 114 个名称。这里只检查名称覆盖，功能能否验收以[实际证据与边界](compatibility.md)为准。

[0.22.0 功能审计](audit-0.22.md)和[216 个参数位置的覆盖表](biomod2-parameters-0.22.md)按发布标签冻结。下方入口更新至本地 0.23.0。名称清单与逐项运行证据分别维护。

## 功能及方法

| 功能 | 参考名称 | 软件入口及结果 | 已核验范围与缺口 |
|---|---|---|---|
| 数据准备 | `BIOMOD_FormatingData`、`BIOMOD.formated.data`、`BIOMOD.formated.data.PA`、`get_species_data`、`get_formal_data`、`get_eval_data` | 采样与数据核查、samples.csv、evaluation.csv、background.csv | 已核验基准表及 WGS84、Web Mercator 和 WGS84 UTM 栅格。其他投影、任意矢量数据源与部分缺失值策略尚未覆盖。 |
| 背景点 | `bm_PseudoAbsences`、`bm_PseudoAbsences_random`、`bm_PseudoAbsences_disk`、`bm_PseudoAbsences_sre`、`bm_PseudoAbsences_user.defined` | 参考抽样、背景组、优先列、优先掩膜和 pa_table.csv | 真实点与栅格对照见 check_background.py、check_levels.py。不同投影坐标系和全部掩膜组合仍须对照。 |
| 分类变量和抽样 | `bm_SampleFactorLevels`、`bm_SampleBinaryVector` | 分类水平覆盖、优先列、二元向量抽样 | 覆盖优先列、已采水平和原始候选池。采样页支持按顺序追加多张优先掩膜。对照 3 个种子和 3 种优先设置，18 个代表像元编号全部匹配。 |
| 划分 | `bm_CrossValidation`、`bm_CrossValidation_block`、`bm_CrossValidation_env`、`bm_CrossValidation_kfold`、`bm_CrossValidation_random`、`bm_CrossValidation_strat`、`bm_CrossValidation_user.defined`、`get_calib_lines` | calibration.csv、partitions.csv、核查报告 | 空间、环境、重复及用户设计有独立输入。另核验五种非二元响应的 245 组空间划分和 135 组随机或 K 折重复。无零值时采用显式高低响应子集，与参考高层接口的单值回收行为有差异。 |
| 建模配置 | `bm_MakeFormula`、`bm_ModelingOptions`、`BIOMOD.options.dataset`、`BIOMOD.options.default`、`get_options` | 高级参数、参数预设、project.json、metrics.json | 覆盖一次、二次、三次、平滑及交互项。已映射 Bigboss 的 GLM、CTA、GBM、RF、RFd、MARS、SRE 和 XGBOOST 主要参数。尚未覆盖全部控制项和用户函数。 |
| 调参 | `bm_Tuning` | 训练数据内部的分折搜索和候选日志 | 原生网格和指标已实现。评分缺失的候选保留错误原因并跳过。外部调参器、搜索空间和控制参数仍有差异。 |
| 训练 | `BIOMOD_Modeling`、`bm_RunModel`、`bm_RunModelsLoop`、`bm_SRE`、`get_built_models`、`get_formal_model`、`get_scaling_model` | 按算法指定背景组、分折训练、参数与校准、catalog.json、models.json、fitted_models.csv | 14 个二元模型，38 个非二元组合。参考 RF、RFd 可核查分类投票及回归边界调整。预设、默认失败与后端替代分别记录，不能据此认定训练过程完全相同。 |
| 指标 | `bm_CalculateStatAbun`、`bm_CalculateStatBin`、`bm_FindOptimStat`、`get_optim_value`、`get_evaluations` | evaluations.csv、metrics.json、训练阈值和筛选依据 | 已核验二元、连续和类别的固定案例。指标说明、`--metrics` 与 metric_guide.csv 提供目标值和方向，已核验 16 个二元目标值。 |
| 模型分析 | `bm_ModelAnalysis`、`bm_VariablesImportance`、`get_variables_importance` | model_analysis.csv、fit_statistics.csv、importance.csv、permutation.csv、importance_summary.csv | 有曲线、残差与各折置换对照。常量预测记缺失。标签冲突保留输入表的原始标签。 |
| 模型重载 | `BIOMOD_LoadModels`、`load_stored_object`、`get_kept_models`、`get_predictions`、`predict`、`get_projected_models` | 模型重载、训练与预测导出、成员清单、图层列表 | 使用 Sdmflow 原生模型格式。未支持加载任意 RData 或第三方自定义对象。 |
| 集合预测 | `BIOMOD_EnsembleModeling`、`BIOMOD_EnsembleForecasting` | 多规则筛选、重组、ensembles/index.html、scores.csv、各组 members.json 与 metrics.json | 可按各组共同训练、共同留出和外部行评分。跨任务留出合并、集成重要性、直接复用投影栈和全部不确定性表达仍待补齐。 |
| 栅格与范围 | `BIOMOD_Projection`、`bm_BinaryTransformation`、`BIOMOD_RangeSize`、`bm_RangeSize` | 情景、二值和过滤、差异图、范围与面积统计 | 已核验同投影重采样及两期变化。已核验 Web Mercator 与 WGS84 UTM 转入 EPSG:4326。已验证跨 180° 的四个 UTM 分区及同一全球数据集变换经度前后的范围统计。其他坐标系与全部分类变化策略未完成。 |
| 诊断图 | `bm_PlotEvalBoxplot`、`bm_PlotEvalMean`、`bm_PlotRangeSize`、`bm_PlotResponseCurves`、`bm_PlotVarImpBoxplot`、`plot` | 离线报告及交互式地图 | statistics.html 及汇总表提供 7 种分组。已与 GLM、SRE 的参考均值、标准差和置换结果核验，其他场景和样式仍需扩展。 |
| 复现与归档 | `BIOMOD_Report`、`.transform_model.as.col`、`print`、`show`、`summary` | report.html、report.md、ODMAP.csv、reproduce.md、批次索引 | 工作流字段和报告核验已开展。独立复现说明使用 Sdmflow 项目，未支持所有 RMarkdown 模板及格式转换。 |
| 工程路径与内存 | `free`、`set_new_dirname` | 相对路径解析、结果目录复核、按需读取、自动资源释放 | 可将已核验的单次、批量或核查工程导出为相对路径副本，入口位于采样与数据核查页。“重新定位原始文件”按 SHA-256 匹配逐项选择的备份。受损的迁移副本沿用原结果清单和摘要。不能用不同内容的数据替换历史输入。 |
| 维护函数 | `zzz_bm` | 独立测试目录和未完成输出清理 | 上游包检查后的清理函数，未在用户工作区执行上游清理行为。 |

## 模型与数据结构

下列类型按用途对应 Rust 训练数据、结果目录或 JSON 对象。并不提供 R 的 S4 二进制序列化。对应类型的训练和预测验收按具体算法、数据和参数分别记录。

- 单模型包括 `ANN_biomod2_model`、`CTA_biomod2_model`、`DNN_biomod2_model`、`FDA_biomod2_model`、`GAM_biomod2_model`、`GBM_biomod2_model`、`GLM_biomod2_model`、`MARS_biomod2_model`、`MAXENT_biomod2_model`、`MAXNET_biomod2_model`、`RF_biomod2_model`、`RFd_biomod2_model`、`SRE_biomod2_model`、`XGBOOST_biomod2_model`。
- 集合模型包括 `EMca_biomod2_model`、`EMci_biomod2_model`、`EMcv_biomod2_model`、`EMfreq_biomod2_model`、`EMmean_biomod2_model`、`EMmedian_biomod2_model`、`EMmode_biomod2_model`、`EMwmean_biomod2_model`。
- 输出与基础对象包括 `BIOMOD.ensemble.models.out`、`BIOMOD.models.options`、`BIOMOD.models.out`、`BIOMOD.projection.out`、`BIOMOD.rangesize.out`、`BIOMOD.stored.data`、`biomod2_ensemble_model`、`biomod2_model`。

## 上游标记为弃用的入口

`.transform.outputs.list`、`BIOMOD_CrossValidation`、`BIOMOD_ModelingOptions`、`BIOMOD_PresenceOnly`、`BIOMOD_Tuning`、`BinaryTransformation`、`Find.Optim.Stat`、`ProbDensFunc`、`calculate.stat`、`getStatOptimValue`、`makeFormula`、`models_scores_graph`、`response.plot2`、`sample.factor.levels`、`sre`、`variables_importance`。

旧函数名保留在核查清单中。软件通过当前工作流承接其适用功能，不提供兼容 R 调用签名的解释器。旧名的特殊行为未单独逐个复现。
