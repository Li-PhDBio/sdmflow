# Sdmflow 功能与验收记录

对照版本为 [biomod2 4.3-4-9](https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6)。以[公开工作流和方法说明](https://biomodhub.github.io/biomod2/reference/index.html)为参照。Sdmflow 提供本地桌面工作流、可保存的 JSON 工程以及 Rust 模型格式。R 的 S4 对象、RData 工程或任意 R 函数不能直接导入。

## 交付功能和对应接口

| 工作流 | 软件入口与检查位置 | 验证边界 |
|---|---|---|
| BIOMOD_FormatingData | 记录 CSV、表格环境列、对齐栅格、掩膜、去重和独立验证集 | 数值和整数分类环境变量。栅格输入限 EPSG:4326 北向上单波段 GeoTIFF |
| bm_PseudoAbsences | 随机、距离、环境包络、用户掩码、重复任务 | 自定义掩码和排除独立像元有回归测试。随机数序列不与 R 逐项绑定 |
| bm_CrossValidation | 随机留出、K 折、空间块、经纬度分层、环境梯度、用户折表 | 固定折表逐行比对。六组受控分区对照覆盖空间块及分层内部，对切点、梯度外和单类折另行检查 |
| bm_MakeFormula / bm_ModelingOptions | 高级面板、公式展开、分类变量、树参数 | 提供原生参数。部分参考包的预设、平滑方法和算法参数不同 |
| bm_Tuning | 外层训练集内部的多折候选比较 | 七种算法有内层候选，其他模型使用固定设置。未覆盖所有 R 后端的调参器 |
| BIOMOD_Modeling | 14 种二元模型路径、6 类响应、逐折评估以及全数据重训 | 13 种原生路径和一个可选 Java 后端。算法同名不表示与 R 的所有求解或随机细节一致 |
| bm_FindOptimStat | metrics.json 的原始值、参考优化分数及训练折阈值 | 按参考脚本核查 16 个二元、6 个连续和 4 个分类指标条目。MPA 在参照结果中只返回阈值 |
| bm_VariablesImportance / bm_ModelAnalysis | importance.csv、residuals.csv、单变量和双变量曲线 | 置换使用全样本模型，残差使用留出预测，分类时报告误分类 |
| BIOMOD_EnsembleModeling | 成员筛选、均值、中位数、加权、投票、变异系数、区间、众数及频率 | 分组按背景组、算法和重复任务组织，跨任务合并的是完整重训模型。非所有成员都通过阈值时按纳入清单计算 |
| BIOMOD_Projection / BIOMOD_EnsembleForecasting | 当前环境、未来或其他区域情景、逐变量对齐、clamping.tif、表格预测 | 主验证为 GLM 和 SRE 两期栅格。参考调用显式设置 SRE 的 do.extrem 为 TRUE，保存训练边界 |
| bm_BinaryTransformation / BIOMOD_RangeSize | 个体和集成二值、过滤、范围差异、面积和分类统计 | 二元范围比较使用共同有效像元。球面近似面积与计数分开。未验证所有有序响应转换 |
| BIOMOD_LoadModels | 从 models.json 加载已完成工程并重投影 | 检查来源摘要和变量顺序。限本软件模型格式 |
| BIOMOD_Report / bm_Plot 系列 | report.md、离线 report.html、双变量图和逐行数据 | 评估分布、指标均值、变量重要性、响应曲线、残差和范围图采用原生图表形式 |

## 核对结果

用参考包自带的 GuloGulo 示例测试 2488 个记录、5 个变量和 5 折，校准标签和留出折完全固定。GLM 使用等权、无惩罚的一阶公式。折外预测最大绝对误差小于 3e-9。两期单模型、集成均值与过滤图的最大绝对误差小于 1e-6，SRE、二值和变化栅格的类别完全一致。直接调用 bm_SRE 与默认模型重载曾出现差异。检查发现，未记录边界时参考对象的 extremal_conditions 为空，导致高层预测全为 1。显式保留边界后重复核对通过。EMciInf 和 EMciSup 复现参考投影的取整区间，EMcv 采用百分比。另存未取整区间与无量纲变异系数。

对 CTA、RF、RFd、GBM、XGBOOST、MARS、FDA、GAM、MAXNET、ANN、DNN 采用固定三组种子比较折外预测。ANN 默认配置在两个种子上失败。采用按训练折标准化、明确层结构的配对配置后，ANN 和 DNN 达到预设筛查要求。Maxent 使用官方 3.4.4 的输出独立核对，六次比较最大绝对差小于 6e-8。

在预设的 144 行样例上，另外五种响应分别与相应 GLM 或分类树做全数据及折外比较。计数、丰度、相对丰度最大差小于 1e-6。多分类和有序分类标签一致。其余组合的矩阵测试检查可运行性、有限值、类别和导出，不能代替真实生态数据上的跨软件验证。

## 测试环境与局限

本机 Windows x64 下使用隔离目录，验证静默安装、非空目录保护、卸载保留用户文件、无外部运行时路径下的计算和模型重载。这些测试没有使用一台另行重装的 Windows 电脑。当前尚未完成跨硬件验证、全部参数组合的数值对照或研究室内测。首次公开分发前须另行确定许可、签名和第三方组件分发方案。
