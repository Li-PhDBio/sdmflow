# 独立数值验证

参考版本固定在 [biomod2 4.3-4-9](https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6)。R 包只用于离线验证。运行时不加载 R。脚本不安装依赖，也不下载用户数据。

- `reference.R` 使用人工输入生成对照表。生成环境需要 R、锁定版本的 biomod2、R.utils、ENMeval 及其依赖。以新建的空目录作为工作目录，并传入另一个已存在的目录作为第一个参数。参考版本见 fixtures/versions.csv。
- `real_data.R` 使用基准包自带的 DataSpecies、bioclim_current、bioclim_future。传入新的空目录，生成 GuloGulo 的固定折表、单层栅格、GLM 和 SRE 逐行对照结果。保留本地输出，仓库不分发这些研究资料和拟合对象。
- `cargo test --locked -p sdmflow-engine --test biomod` 直接检查已保存的对照表。对二元指标同时保存原始值和参考包优化后的分数。MPA 使用阈值字段，分数为缺失。标量对照的绝对误差上限为 1e-8。二值化和范围变化要求逐项完全一致。对照表的覆盖范围以实际执行的断言为准。

每次改变算法参数、输入或基准版本后，须用新的输出路径重跑并保留执行状态。未通过的项目保持未验收。

## 真实样例和多模型验收

1. 在新的本地目录执行 `Rscript --vanilla real_data.R <基准目录>`。数据来自 biomod2 自带的 DataSpecies 及两期环境栅格，使用 GuloGulo、五个气候变量和预先生成的五折表。
2. 执行 `python compare_real.py <Sdmflow.exe> <基准目录>`。取该脚本打印的原生输出路径，再运行 `Rscript --vanilla check_projection.R <基准目录> <原生输出路径>`。分别核对源行和像元、五个变量、折外预测、全数据预测、两期有效掩膜、适生性与变化分类。连续预测容差为 1e-6，二元结果逐项核查。
3. 用 `Rscript --vanilla real_models.R <基准目录> <模型目录> CTA RF RFd GBM XGBOOST` 生成额外参考结果。用 `python compare_models.py <Sdmflow.exe> <基准目录> <模型目录>` 比较预先固定的三组种子。当前筛查要求每个后端的平均绝对 AUC 差不超过 0.03 且各次预测 Pearson 相关系数均不低于 0.90。参照包的二元预测有千分位取整。筛查通过不表示内部实现、所有调参选项或其他数据集均一致。
4. 对比脚本不替代独立生态验证。所有基准数据、临时输出、拟合对象和日志保留在本地。从未核验的第三方来源获得的 R 数据文件不应当作为基准加载。

本次样例共 2488 条记录。GLM 使用等权、无惩罚的一阶公式，折外概率最大绝对差 2.63e-9。SRE 在分位数 0.025 下的折外和全数据分类一致。两期均值、二值和过滤结果通过逐像元核查。CTA 和 GBM 初次比较未通过，随后核对参考模型参数，补入代价复杂度剪枝并修正提升树层数及抽样默认值，使用同一标准重新比较。五个树模型在这个示例的三组种子上通过上述筛查。其他算法不包含在这项结论中。

## 非线性模型与 Java Maxent

- MARS、FDA、GAM 和 MAXNET 使用 real_models.R 与 compare_models.py，在两个命令最后都指定这四个算法。样条采用不同平滑与基函数策略。单物种对照用于发现偏差，无法证明所有参数等价。
- 原始 ANN 默认参考配置在种子 42 和 2718 上未生成可用模型。为区分输入尺度与算法差异，另用 networks.R 分别按训练折标准化，并明确指定网络结构，以不同输出目录保存。运行 compare_models.py 时将参考路径指向该目录，指定 ANN DNN。对照只覆盖这些配置。若安装 CPU 版 Torch，应关闭 GPU 并限制线程。
- compare_maxent.py 使用官方 Maxent 3.4.4 的 SWD 输出，分别核对五个留出折和全样本重训的 cloglog 分值。传入带本地组件的可执行文件和 real_data.R 生成的基准目录。允许绝对差 2e-5。原生 lambda 解码器拒绝不识别的特征。当前基准仅含连续变量，未启用阈值特征和样本单独加权。
