# Sdmflow 0.29.0

**在浏览器中完成物种分布建模，从发生记录到适生区变化图。**

Sdmflow 是运行在 Linux 服务器上的中文科研工作台。用浏览器上传观测表或读取服务器上的环境栅格，就能核查样本、划分训练集、比较候选模型并投影到新情景。关闭浏览器后，服务器继续计算。

**[下载完整版 · 107.6 MiB](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.29.0/Sdmflow-0.29.0-linux-amd64-full.tar)**　[下载原生精简版 · 5.4 MiB](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.29.0/Sdmflow-0.29.0-linux-amd64-native.tar)　[SHA256SUMS](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.29.0/SHA256SUMS)　[发布说明](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.29.0)

[系统配置](#系统配置) · [快速部署](#快速部署) · [部署与端口配置](packaging/linux/README.md) · [方法与边界](docs/methods-0.29.md) · [验证记录](validation/v029/README.md)

![在 ENMeval 中按原始候选编号比较参数和评价结果](docs/screenshots/v0.29.0/enmeval-candidates.png)

*内置欧洲冷杉（Abies alba）示例。三组特征类和两个正则化倍数组成六个候选，可选取其中几组对照，保留原始编号和拟合结果。*

## 选择版本

| 离线部署包 | 常规二元算法 | ENMeval 评估 | 适合谁 |
| --- | ---: | --- | --- |
| [完整版](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.29.0/Sdmflow-0.29.0-linux-amd64-full.tar) | 14 种 | maxnet、BIOCLIM、Java Maxent | 需要 Maxent 3.4.4、MAXENT 折内选参或权重文件的研究 |
| [原生精简版](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.29.0/Sdmflow-0.29.0-linux-amd64-native.tar) | 13 种 | maxnet、BIOCLIM | 只用 Rust 算法，希望减少离线传输和镜像体积的研究 |

两个包使用同一套 Rust 服务和浏览器界面。完整版内置 Java 运行环境，精简版保留 Rust 实现的 **MAXNET**。服务器无需另装 Rust、R、Python 或 Java。Windows、macOS 和 Linux 用户都能通过浏览器访问。R 包仅用于独立的数值验收。需要本机桌面程序时可使用 [Windows v0.24.0](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.24.0)。

## 系统配置

下表给出单实例使用默认安装脚本时的**服务器选配建议**。浏览器所在的电脑只负责交互和显示。

| 项目 | 最低配置 · 入门与小样例 | 推荐配置 · 日常科研 |
| :--- | :--- | :--- |
| 适用场景 | 单物种、少量变量、基础五折验证 | 多算法集合、批量候选比较、多情景投影 |
| 操作系统 | 64 位 Linux，x86-64 / AMD64 | 受维护的 64 位 Linux 长期支持版，x86-64 / AMD64 |
| 处理器 | 4 个逻辑 CPU 或 4 vCPU | 8 vCPU 或以上，优先高单核性能 |
| 内存 | 8 GiB | 16 GiB 或以上 |
| 可用磁盘 | 10 GiB，另备原始数据空间 | 50 GiB 或以上，建议 NVMe SSD，另备数据与备份空间 |
| 显卡 | 无需独立显卡 | 无需独立显卡或 CUDA |
| 容器环境 | Docker Engine 28 或更新版本 | 受维护的稳定版，本次验证使用 29.1.3 |
| 浏览器 | 支持现代 JavaScript 的桌面浏览器 | 最新稳定版 Chrome 或 Edge，建议 1920 × 1080 显示器 |

**主机与容器的区别**　[安装脚本](packaging/linux/deploy.sh) 默认给单实例设置 **4 CPU、6 GiB 内存** 的上限。推荐规格为操作系统、磁盘缓存和其他服务留出余量。升级主机不会自动提高单实例上限。工作量还受栅格分辨率、图层数、候选数、分折和并行度影响。高分辨率项目建议先用单个情景估算资源用量。

<details>
<summary>小规格实测与磁盘估算</summary>

两版都在 **2 CPU、2 GiB** 限额的独立容器中跑通了欧洲冷杉示例。完整版还在默认 **4 CPU、6 GiB** 限额下通过同一组测试。小规格使用了单独的容器限额，未测定硬件的绝对下限。

样例使用 234 条发生记录、1,000 个背景点、3 个环境变量和 150 × 120 网格。共 8 个任务全部完成，核验了 402 个产物的 SHA-256 校验值。同一任务在不同配置中的输出地图逐字节一致。[查看配置验证记录](validation/v029/resources.md)

单张未压缩 Float32 栅格约占“列数 × 行数 × 4 字节”。例如 10,000 × 10,000 的一张图约占 381 MiB。多个情景、模型和不确定性图层会分别占用空间，还需为中间文件、上传和归档留出余量。

</details>

## 快速部署

将上面选定的离线包和 [SHA256SUMS](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.29.0/SHA256SUMS) 放在同一目录。下面使用完整版。精简版把 `full` 换成 `native`。

~~~sh
edition=full
pkg="Sdmflow-0.29.0-linux-amd64-$edition"
grep -F "  $pkg.tar" SHA256SUMS | sha256sum --check - &&
  tar -xf "$pkg.tar" &&
  cd "$pkg" &&
  ./deploy.sh --port 18080 --listen-port 8080
~~~

也可以运行 `./deploy.sh --configure` 交互设置端口。需要读取服务器已有 CSV 和 GeoTIFF 时，追加 `--data /srv/sdm-data`。选择单独的科研数据目录，服务将其只读挂载。未挂载该目录时仍可以从浏览器上传。

默认只发布到服务器的回环地址。通过 SSH 远程使用时，在自己的电脑建立转发。按服务器配置替换登录名、服务器名和 SSH 端口。

~~~sh
ssh -N -L 127.0.0.1:18080:127.0.0.1:18080 user@server
~~~

在服务器的安全终端执行 `docker exec sdmflow /opt/sdmflow/sdmflow-server token` 读取访问令牌，浏览器打开 [http://127.0.0.1:18080](http://127.0.0.1:18080)。一个令牌可以访问对应工作卷内的全部项目。请勿在网址、截图或公开问题单中粘贴令牌。不同课题组请分别配置实例和工作卷。

修改已受管实例时，在连接设置中生成命令。例如 `./deploy.sh --name sdmflow --change-port 19090 --listen-port 8123`。切换前检查活跃任务，失败后尝试恢复原实例。浏览器无权管理 Docker。

## 两条常用分析路径

**常规模型与集合**　先核查记录和训练掩码，再选择单模型、训练与验证方式、集合分组和筛选指标。可按算法与折号查看实际参数，检查折外预测，比较当前与未来情景。独立工具页支持直接用已有观测和预测做阈值优化、评分、过滤、两期范围变化和 SRE 包络分析。

**ENMeval 候选评估**　发生点和背景点可以分别上传。选择 maxnet、Java Maxent 或 BIOCLIM，再配置分区、特征类、正则化倍数、遗漏率和排序依据。可重拟合零模型、检查多变量环境相似性，并用归档模型对新环境投影。

![分区点位和组别，可区分发生记录与背景点](docs/screenshots/v0.29.0/enmeval-partitions.png)

## 用内置示例完成一次分析

1. 打开「欧洲冷杉」示例。核对 234 条发生记录和 3 个环境变量。
2. 进入「工作流」，检查可达区和采样规则。运行核查，查看各折的训练、验证和排除记录。
3. 先用 GLM 与 SRE 训练。若只希望评估分折效果，可选择「仅验证」，它不会拟合全量模型。
4. 在「结果与地图」中查看折外评价、收敛提示和预测图层。可逐像元取值，按阶段下载结果，或保存工程版本。

## 可以做哪些分析

| 研究环节 | 功能 |
| --- | --- |
| 研究区与数据 | CSV、GeoTIFF、手绘边界、GeoJSON、最小凸多边形、点缓冲、掩膜和可恢复草图 |
| 采样与变量筛选 | 空间稀疏化、环境分箱、调查强度加权抽样、折内 Pearson 或 Spearman 相关、VIF 与变量保护 |
| 空间验证 | 经验半变异函数、分块距离建议、空间网格、地点分组、用户指定折号、逐折缓冲排除 |
| 调参与候选管理 | 多参数搜索、AUC、两种遗漏率、模型复杂度、AICc、候选排序、短名单和参数复用 |
| 预测与解释 | 单模型与集合预测、情景批量投影、响应曲线、变量重要性、适用范围 AOA、局部样本密度 LPD |
| 变化与复现 | 适生区面积变化、质心位移、多气候模式方差分解、分阶段 ZIP、SHA-256 清单和完整工程迁移 |

**二元建模算法**包括 GLM、SRE、CTA、GAM、RF、RFd、GBM、XGBOOST、MARS、FDA、ANN、DNN、MAXNET，以及完整版中的 MAXENT。其他响应类型支持的算法以界面列出的集合为准。

![ENMeval 分区环境相似性，对照每个分区与其余样本的环境范围](docs/screenshots/v0.29.0/enmeval-similarity.png)

## 数值口径与已知限制

- 新建工程的原生 MAXNET 默认开启自适应重启，上限 5,000 步。旧工程按保存参数恢复。另有 glmnet 参考路径供对照，它使用独立的正则化路径与停止判据。
- MAXNET 的 AICc 需要明确、可比的等权训练背景域。不要跨训练子集或不同背景域比较 AICc。内层调参分数不能代替独立验证。
- 逐折缓冲排除仅影响相应外折。多折全量拟合仍使用全部有效样本，当前不能同时启用逐折缓冲和 AOA。
- 原生计算参考了 biomod2、ENMeval、blockCV、SDMtune、flexsdm、Wallace、CAST、maxnet 等工具的方法。算法、软件包版本和参数口径会影响输出。参考配置通过统计筛查也不代表每一个预测值都相同。

0.29 在独立容器中调用真实 R 包并逐项核对。表格和栅格任务分别保留原包值、Rust 计算值、容差和差异。历史集合试验的正式结果有 18 项不同，主要来自投票阈值与权重舍入。使用并列保存的参考图层时 190 项均通过。不同功能的验证范围见[本版验证说明](validation/v029/README.md)、[早期算法对照](validation/v027/README.md)和[历史集合试验](validation/v026/README.md)。

ENMeval 2.0.6 在开启限幅的空间验证中可能少取验证背景。Sdmflow 保留全部有效背景，原包和单行修正后的对照分别保存。发生点和背景相同不代表记录冲突。MARS 训练出现边界拟合时会单独提示。原生归档支持校验、迁移和投影，不执行用户上传的 R 代码或第三方 S4 对象。

在公开六物种对照中，以 11 种算法和 6 个物种组成 66 个比较单元。按常规参数通过 56 个，采用与 R 对齐的参考参数则通过 66 个。涉及结果差异时，先查看[具体物种和算法](validation/v029/species_comparison.csv)。使用 AICc、逐折评价或边界拟合诊断前请核对数据与模型假设。

## 升级与开发

升级前先等待任务完成，记录并备份工作卷。保留旧容器供回退，避免两个实例同时写入一个工作卷。容器更换、端口设置和数据目录的处理方法见 [Linux 部署手册](packaging/linux/README.md)。

- [服务器架构、构建与 API](docs/server.md)
- [历史 Windows 桌面版](README.windows-0.24.md)
- [全部发布与下载](https://github.com/Li-PhDBio/sdmflow/releases)

如需报告问题，请附上版本、响应类型、算法配置、错误编号及可公开的最小复现数据。请先移除访问令牌、私有服务器地址和敏感物种坐标。
