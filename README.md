# Sdmflow

**Windows x64 · 中文桌面软件 · 0.20.0**

Sdmflow 用于物种分布建模（Species Distribution Modelling，SDM）。导入单物种观测表和环境变量，检查采样与交叉验证分组，再训练、比较模型。把同一组模型投影到不同环境情景后，可以在地图上查看适生区的新增、丧失和稳定区域。

**[下载 0.20.0 Windows x64 安装包](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.20.0/Sdmflow-0.20.0-Windows-x64-Setup.exe)** · [发布说明](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.20.0) · [使用说明](docs/desktop.md) · [验证结果与已知差异](docs/compatibility.md)

![Sdmflow 0.20.0 的 Windows 原生工作台，左侧为五步导航，中央导入观测表和环境图层，右侧核对工程设置](docs/screenshots/v0.20.0/workspace-light.png)

上图是 0.20.0 新建工程时的实际窗口。左侧依次进入工程数据、采样核查、模型设置、情景投影和结果与报告。按 Alt + 1 至 5 也可切换页面。

<details>
<summary>查看同一工作台的深色外观</summary>

![Sdmflow 0.20.0 深色外观，工程数据页面与工程检查器](docs/screenshots/v0.20.0/workspace-dark.png)

</details>

## 安装与升级

完整安装包支持离线运行。模型计算使用 Rust，MAXENT 使用随包提供的专用 Java 运行时。无需另外安装 R、Python、QGIS 或 Java。

1. 下载上方的 `.exe`。本版未签名，安装前可在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 .\Sdmflow-0.20.0-Windows-x64-Setup.exe`，与下方校验值核对。
2. 在空目录中安装，完成后启动 `Sdmflow.exe`。升级时请使用新目录并保留旧工程副本。
3. 需要自行编译时，请看[源码构建](#源码构建)。GitHub 的 Source code 压缩包仅含源码。`install.bat` 只会启动本地已有的 `artifacts\Sdmflow-Setup.exe`。

**0.20.0 安装包 SHA-256**

```text
65F6014428070524D2303664E827D5575A07BC9AE5A6591F2B2C0158A25EEF51
```

## 最近两个版本

| 版本 | 主要变化 | Windows x64 |
|---|---|---|
| [0.20.0](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.20.0) | 五页原生工作台、工程检查器、深浅外观、CSV 预览和独立评分查看。修复跨工程切换时的旧内容残留 | [下载安装包](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.20.0/Sdmflow-0.20.0-Windows-x64-Setup.exe) |
| [0.19.0](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.19.0) | 并行拟合、逐折变量重要性和 7 种分组统计。修复独立评估判重、基准图核验、重组摘要和调参评分缺失问题 | [下载安装包](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.19.0/Sdmflow-0.19.0-Windows-x64-Setup.exe) |

[逐版更新记录](CHANGELOG.md) · [所有 GitHub Releases](https://github.com/Li-PhDBio/sdmflow/releases) · [biomod2 接口清单](docs/biomod2-interfaces.md)

## 第一次建模

### 1. 准备观测表

每个 UTF-8 CSV 只放一个物种，经纬度以十进制度表示。下方三行仅演示字段格式，不足以完成交叉验证。

```csv
species,longitude,latitude,presence
Example_species,102.35,25.04,1
Example_species,103.12,25.61,0
Example_species,102.78,24.53,1
```

- **只有出现点**　保留 `species`、`longitude`、`latitude`，在软件中设置背景点抽样方法。未经调查的位置不要填成实测缺失。
- **实测有无**　增加 `presence` 列，1 表示出现，0 表示实测缺失。选择“实测有无”后不再额外抽取背景点。
- **其他响应**　使用 `response` 列，选择计数、丰度、相对丰度、多分类或有序分类。类别按从 0 开始的连续整数编码。

### 2. 选择环境变量

| 数据形式 | 操作 | 主要输出 |
|---|---|---|
| 环境栅格 | 按 Ctrl 多选 1 至 24 张单波段 GeoTIFF，文件名作为变量名 | 预测栅格、逐行预测与验证结果 |
| 已提取环境值的表格 | 将环境列命名为 `var_bio1`、`var_bio12` 等，以 `var_` 开头 | 逐行预测与验证结果 |
| 多期情景 | 将各期同名变量放在不同文件夹中，并指定一致的目标网格 | 各期投影及可比较区域的变化图 |

优先使用对齐的 WGS84 经纬度栅格。Web Mercator 和 WGS84 UTM 输入可按目标网格重采样。分类变量及掩膜使用最近邻。独立模板可固定输出范围和分辨率，具体见[坐标系与重采样](docs/desktop.md#坐标系与重采样)。

### 3. 核查、训练和查看结果

1. 打开 **采样核查**，选择 **仅核查并导出分折**。检查每折样本数和类别构成。同一地点有多期记录时，可用自定义折表让同一地点始终落在同一折。
2. 选择模型和验证方法。初次使用二元数据时，可先用 GLM 和 SRE 跑通流程。需要对照 biomod2 时，在 **模型设置 → 参数预设与校准** 选择参考参数。
3. 点击 **开始建模 / 续跑**。结果写入观测表旁的 `Sdmflow-时间戳` 目录。打开 **查看报告与图表** 检查折外表现，再查看地图与像元值。
4. 需要在新环境上预测时，使用 **加载模型投影** 打开已保存的 `models.json`。迁移到另一台电脑前，可导出包含原始数据的工程副本。

### 参数选择与复现

新工程默认手动设置，并行训练上限为 1。需要与 biomod2 配对比较时，可选择“按算法应用参考参数”。固定 cito 方案使用两层各 50 个单元，跳过 DNN 的宽度搜索。其他模型仍可调参。

![Sdmflow 0.20.0 原生模型设置页，选择 GLM、SRE 和 DNN 后的训练与集成选项](docs/screenshots/v0.20.0/model-settings.png)

上图展示一组参考参数示例。DNN 选用 cito 低学习率方案（SGD 0.001），并行上限为 8。实际并发数由处理器和内存估算决定，MAXENT 单独运行。

查看 `metrics.json` 的 `base_settings` 与 `effective_settings` 可以区分搜索前和实际采用的参数。旧版 0.17.0 的实际选中值请查看 `tuning` 中的 `chosen`。

## 模型与结果

二元数据支持 14 种算法，包括 GLM、GAM、CTA、RF、RFd、GBM、XGBOOST、MARS、FDA、SRE、ANN、DNN、MAXNET 和 MAXENT。其他响应类型各有适用的模型集合，详见[响应数据和算法](docs/desktop.md#响应数据和算法)。

| 想核查的问题 | 建议查看 |
|---|---|
| 哪些记录参与训练，哪些用于验证？ | `samples.csv`、`calibration.csv` |
| 各折的预测、评分和模型参数是什么？ | `folds/`、`metrics.json`、`fitted_models.csv` |
| 随机森林的原始票数是多少？ | 使用参考分类森林时查看 `RF_votes.csv` 和 `RFd_votes.csv` |
| 不同环境情景下的预测有何变化？ | `current/` 和各情景目录中的 GeoTIFF、`range.json` |
| 如何复核数据来源、重载和复现结果？ | `project.json`、`models.json`、`audit.json`、`reproduce.md` |
| 如何比较分组评分和逐折变量重要性？ | `statistics.html`、`evaluation_summary.csv`、`permutation.csv`、`importance_summary.csv` |
| 如何离线查看图表或整理方法记录？ | `report.html`、`report.md`、`ODMAP.csv` |

## 验证范围

- **0.20.0 的功能回归**　独立测试覆盖 24 组窗口操作，包括 14 个二元模型的 84 次拟合、取消续跑、模型重载和工程迁移。与 0.19.0 比较的 1,371 个抽查文件中，1,357 个逐字节相同，另外 14 个只改变了 ODMAP 中的软件版本号。
- **0.19.0 的数值对照**　在 GuloGulo 和 PantheraOnca 上完成 24 项二元 cito 对照，在 DataSTOC 上复核 14 项非二元对照，均达到原有门槛。另核对 112 个分组统计量与 300 项置换评分。新物种仍需单独验证。

Sdmflow 以 [biomod2 4.3-4-9](https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6) 为对照。达到验收门槛不代表逐点预测完全一致。目前尚未验证全部参数和接口。软件使用自己的工程与模型格式，不直接导入 RData、S4 对象或自定义 R 函数。已在隔离进程环境中测试安装版，全新断网 Windows 的验收仍待完成。研究使用前请核对[数据、门槛及已知差异](docs/compatibility.md)。

<details>
<summary>查看 0.17.0 随机森林的历史对照</summary>

在输入值、顺序、权重和分折相同的条件下，0.17.0 安装版得到以下结果。

| 对照数据 | 本轮结果 |
|---|---|
| GuloGulo · 二元 RF 和 RFd | 179,136 个预测值逐项一致 |
| DataSTOC · 计数、丰度与相对丰度 | 108,324 个预测值的最大绝对误差小于 5 × 10⁻¹⁴ |
| DataSTOC · 多分类和有序分类 | 70,506 组票数全部一致。60 组最高票并列，其中 22 组最终类别不同 |

以上数量按拟合、记录和种子累计。并列时 Sdmflow 固定选取编码最小的最高票类别。参考程序可能选择另一个并列类别。使用回归森林时，还应检查 `metrics.json` 中的 `forest.boundary_repairs`。

</details>

## 版本历史

[逐版更新记录](CHANGELOG.md)列出每个版本的功能变化、复现注意事项、原始提交和代码差异。旧原型的模拟输出不得用于研究分析。

<details>
<summary>展开查看 0.2.0 至 0.20.0 的全部 22 个版本</summary>

| 源码 | 主要变化 | 代码对比 | 发布说明与安装包 |
|---|---|---|---|
| [v0.20.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.20.0) | 原生五页桌面工作台 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/v0.19.0...v0.20.0) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.20.0) |
| [v0.19.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.19.0) | 并行拟合、分组统计与结果校验 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/v0.18.0...v0.19.0) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.19.0) |
| [v0.18.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.18.0) | DNN 训练、实际参数报告与缓存校验 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/v0.17.0...v0.18.0) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.18.0) |
| [v0.17.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.17.0) | 参考随机森林与逐样本投票表 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/513aca63cf26c3fbab7d0a769dd30bc1a02457fb...5d91e4a85f5b87267966b9c26e25a245ba251725) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.17.0) |
| [v0.16.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.16.0) | Bigboss 预设与 GBM 内部选树 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/75c0f2f34a89ee501e4d305d583984015ce2d9b6...513aca63cf26c3fbab7d0a769dd30bc1a02457fb) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.16.0) |
| [v0.15.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.15.0) | 丢失输入的重新定位 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/993cb5c10b17948d6cedd916dd24ddd5f567ae70...75c0f2f34a89ee501e4d305d583984015ce2d9b6) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.15.0) |
| [v0.14.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.14.0) | 非二元交叉验证与六物种投影 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/de189b56583679a22d67cb884a0e14158f98ac07...993cb5c10b17948d6cedd916dd24ddd5f567ae70) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.14.0) |
| [v0.13.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.13.0) | 分类栅格多层优先掩膜 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/1c0c9e80d4c6cf19c0c26eea7d0d86bb6945b6fc...de189b56583679a22d67cb884a0e14158f98ac07) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.13.0) |
| [v0.12.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.12.0) | 跨越 180° 的网格与全球经度换算 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/6bb22e9c483e7118e281ba1fea985ec7de5b1008...1c0c9e80d4c6cf19c0c26eea7d0d86bb6945b6fc) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.12.0) |
| [v0.11.1](https://github.com/Li-PhDBio/sdmflow/tree/v0.11.1) | 独立输出网格模板 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/fdcc6c00b5858eba95e96f997376d967d1206dd1...6bb22e9c483e7118e281ba1fea985ec7de5b1008) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.11.1) |
| [v0.11.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.11.0) | 投影坐标栅格输入 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/41c47f07dd367dceccecd8be2c38492067c55513...fdcc6c00b5858eba95e96f997376d967d1206dd1) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.11.0) |
| [v0.10.1](https://github.com/Li-PhDBio/sdmflow/tree/v0.10.1) | 可迁移工程 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/085f9b05c485cbefe5b9ad9d4c8d709ecbbc818f...41c47f07dd367dceccecd8be2c38492067c55513) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.10.1) |
| [v0.10.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.10.0) | 拟合前数据核查与背景抽样 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/a1401d5889e21ead0585cf53e79a71ae93086a5a...085f9b05c485cbefe5b9ad9d4c8d709ecbbc818f) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.10.0) |
| [v0.9.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.9.0) | 参考参数与折内预测校准 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/d3b4fae235b896bf706536aaf39c35e7d0c613a0...a1401d5889e21ead0585cf53e79a71ae93086a5a) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.9.0) |
| [v0.8.1](https://github.com/Li-PhDBio/sdmflow/tree/v0.8.1) | 复现二元随机分折 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/da7d797e10018c24712ebfe8641ca7b4a51aaea5...d3b4fae235b896bf706536aaf39c35e7d0c613a0) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.8.1) |
| [v0.8.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.8.0) | 折模型归档与交互式地图 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/d9fa659413f5a6f39e49e91ca493e8f2ad92906d...da7d797e10018c24712ebfe8641ca7b4a51aaea5) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.8.0) |
| [v0.7.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.7.0) | 显式重采样与有序等级变化 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/ea8ea5b755404d661e5e1ba3b8ffef252b2fcfc5...d9fa659413f5a6f39e49e91ca493e8f2ad92906d) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.7.0) |
| [v0.6.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.6.0) | 表格建模、独立评估与分组集成 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/0c8daefd37c5fe9e9d96469cde372a5539f6b5c7...ea8ea5b755404d661e5e1ba3b8ffef252b2fcfc5) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.6.0) |
| [v0.5.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.5.0) | 六类响应与训练集内调参 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/61f0a929609744447f7e710e583dcd343d580897...0c8daefd37c5fe9e9d96469cde372a5539f6b5c7) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.5.0) |
| [v0.4.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.4.0) | 扩展算法与离线 Maxent 组件 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/d115fc1b9cf2a8b056d4f33603579f3abc26d443...61f0a929609744447f7e710e583dcd343d580897) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.4.0) |
| [v0.3.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.3.0) | 多模型工程与情景比较 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/c166b61e4aebf6d4bd5020c7da699e8e17eeff56...d115fc1b9cf2a8b056d4f33603579f3abc26d443) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.3.0) |
| [v0.2.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.2.0) | 首个独立 Windows 桌面预览版 | [差异](https://github.com/Li-PhDBio/sdmflow/compare/f401295125602393a149bb9b7df734032aa42cd4...c166b61e4aebf6d4bd5020c7da699e8e17eeff56) | [Release](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.2.0) |

</details>

## 源码构建

在 Windows x64 上准备 Rust、Cargo 和对应的链接工具链。以下 PowerShell 命令在仓库根目录执行。Cargo 缓存和构建结果均放在当前目录内，首次获取依赖需要网络。

```powershell
$env:CARGO_HOME = Join-Path $PWD 'target\cargo-home'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
cargo test --workspace --locked
cargo build --release --locked -p sdmflow-desktop
```

桌面程序生成在 `target\release\sdmflow-desktop.exe`。旧版 `sdmflow-cli` 保留用于迁移和回归测试。原生引擎位于 [crates/sdmflow-engine](crates/sdmflow-engine)，桌面界面与工程管理位于 [crates/sdmflow-desktop](crates/sdmflow-desktop)。

制作分发包时，用 Python 3.11 或更高版本运行 [stage.py](packaging/stage.py)，传入尚不存在的目标目录。需要 MAXENT 时，另传入符合 [maxent.py](packaging/maxent.py) 校验要求的组件目录。随后用 PowerShell 7 运行 [compile-installer.ps1](packaging/compile-installer.ps1)，指定 `-Package`、`-Compiler` 和 `-Output`，使用 NSIS 编译安装器。

[验证脚本与复现方法](validation/README.md) · [开发计划](docs/development-plan.md) · [版本记录](CHANGELOG.md)
