# Sdmflow

Windows x64 独立物种分布建模工作台，当前为 0.17.0 桌面开发版。可离线安装，启动 Sdmflow.exe 即可。开发计划见 [docs/development-plan.md](docs/development-plan.md)。

## 当前可用

- 参考参数和 Bigboss 预设支持分类与回归随机森林，分类结果可逐样本核查各类别票数。
- 支持八种算法的 Bigboss 参数映射、GBM 训练集内部选树和二元 XGBOOST 直方图分裂。
- 可从内容一致的备份恢复丢失、改名或损坏的工程输入，在新目录中核验重建的副本。
- 六类响应均可使用参考随机留出、K 折、空间分块、经纬度分层与环境梯度划分。
- 仅有出现点时，可以给分类栅格按顺序分配多张优先掩膜，覆盖稀有类别。

- 支持 WGS84 经纬度、Web Mercator 和 WGS84 UTM 米制栅格输入，按目标像元中心重采样为经纬度网格。可处理跨越 180° 的局部区域和全球 0–360° 栅格。

- 点击“采样与数据核查”可在拟合前检查采样点、环境值和每一折的构成。支持可迁移工程导出、独立样本核查、不同规模的背景组、按算法指定背景组以及合并训练掩码。

- 桌面选择单物种出现、实测有无、计数、丰度、相对丰度、多分类或有序分类 CSV，可选表内环境变量或 1 至 24 个环境栅格。
- 纯 Rust 读取 GeoTIFF，按条带或瓦片获取共同有效像元。支持 GLM、SRE、CTA、RF、RFd、GBM、二阶梯度提升、GAM、MARS、FDA、MAXNET、ANN 和 DNN。MAXENT 由单独组件提供。可选权重、分折、掩膜、情景、集成和范围变化。
- 输出相对适生性 GeoTIFF、逐样本折外分数与含来源摘要的 JSON 模型，无需安装额外语言环境。
- 桌面可重开工程、检查输出摘要、浏览地图及像元、设置训练掩码、按算法使用参考预设、校准二元预测、复现二元分折、重组已拟合模型和填写 ODMAP 研究信息。

如需与参考计算对照，请在“高级”中进入“参数预设与校准”，启用“按算法应用参考参数”。手动参数和参考预设的验证结果分别列于[兼容性记录](docs/compatibility.md)。

本项目以 biomod2 4.3-4-9 的功能与输出验证为目标。当前覆盖范围及实现差异详见 [兼容性记录](docs/compatibility.md)。旧版 README 和 TODO 已归为历史记录。旧版本模拟输出不得用于科研分析。仓库内 install.bat 只查找本地 artifacts 目录中已构建的离线安装包。用户直接运行随附的安装程序即可。

## 开发

Windows 下执行 `cargo test --workspace --locked` 和 `cargo build --release --locked -p sdmflow-desktop`。桌面版只链接 sdmflow-engine 和桌面版自身的依赖。sdmflow-cli 为旧版迁移和回归验证保留。旧版插件的 Python 测试单独执行。在 Windows 中显式设置工作区内的 CARGO_HOME 和 CARGO_TARGET_DIR。发布构建后，用 Python 3.11 及以上版本运行 packaging/stage.py，传入新的空白目标路径。该脚本核对依赖摘要、收集第三方许可证并打包。用 packaging/compile-installer.ps1 指定 Package、Compiler 和 Output，调用 NSIS 生成离线安装器。离线参考数据生成脚本见 [验证说明](validation/README.md)。

[桌面版使用说明](docs/desktop.md) · [参考接口逐项清单](docs/biomod2-interfaces.md)
