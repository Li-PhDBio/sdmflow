# 独立数值验证

参考版本固定在 [biomod2 4.3-4-9](https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6)。R 包只用于离线验证。运行时不加载 R。脚本不安装依赖，也不下载用户数据。

- `reference.R` 使用人工输入生成对照表。生成环境需要 R、锁定版本的 biomod2、R.utils、ENMeval 及其依赖。以新建的空目录作为工作目录，并传入另一个已存在的目录作为第一个参数。参考版本见 fixtures/versions.csv。
- `real_data.R` 使用基准包自带的 DataSpecies、bioclim_current、bioclim_future。传入新的空目录，生成 GuloGulo 的固定折表、单层栅格、GLM 和 SRE 逐行对照结果。保留本地输出，仓库不分发这些研究资料和拟合对象。
- `cargo test --locked -p sdmflow-engine --test biomod` 直接检查已保存的对照表。对二元指标同时保存原始值和参考包优化后的分数。MPA 使用阈值字段，分数为缺失。标量对照的绝对误差上限为 1e-8。二值化和范围变化要求逐项完全一致。对照表的覆盖范围以实际执行的断言为准。

每次改变算法参数、输入或基准版本后，须用新的输出路径重跑并保留执行状态。未通过的项目保持未验收。
