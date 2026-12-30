# Sdmflow

**在浏览器中完成物种分布建模，从发生记录到适生区变化图。**

Sdmflow 把观测表、环境栅格、空间验证、模型调优和情景投影放在同一个中文工作台中。计算在 Linux 服务器上运行，关闭浏览器后仍会继续。每次任务保留独立配置、样本和结果，可以回看某一折用了哪些记录、为什么选择某个模型，以及哪些区域超出了训练环境。

**[下载 v0.28.0 完整版](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.28.0/Sdmflow-0.28.0-linux-amd64-full.tar)** · [原生版](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.28.0/Sdmflow-0.28.0-linux-amd64-native.tar) · [发布说明](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.28.0) · [部署手册](packaging/linux/README.md) · [版本记录](CHANGELOG.md)

![使用内置欧洲冷杉示例训练后，在浏览器中查看当前气候下的预测概率和图例](docs/screenshots/v0.28.0/habitat.png)

*图中使用内置欧洲冷杉（Abies alba）示例。灰色为无数据区，颜色表示此模型在给定环境下的预测值。*

## 选择版本

| 下载 | 适用场景 | 环境 |
| --- | --- | --- |
| [完整版 · 约 107 MiB](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.28.0/Sdmflow-0.28.0-linux-amd64-full.tar) | 使用 14 种二元算法，包括 Java MAXENT 3.4.4 | Linux x86-64、Docker |
| [原生版 · 约 4.4 MiB](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.28.0/Sdmflow-0.28.0-linux-amd64-native.tar) | 使用 13 种 Rust 算法，包括 MAXNET，无 Java 运行层 | Linux x86-64、Docker |
| [Windows 桌面版 v0.24.0](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.24.0) | 继续使用已发布的本机桌面程序 | Windows x64 |

v0.28.0 是服务器浏览器版。Windows、macOS 和 Linux 用户都可以使用浏览器连接。安装服务器离线包只需要 Docker，客户端不用安装 Rust、R、Python 或 Java。旧桌面版的操作和校验说明见 [Windows 文档](README.windows-0.24.md)。

## 快速部署

在 Linux x86-64 服务器上下载一个安装包和 [SHA256SUMS](https://github.com/Li-PhDBio/sdmflow/releases/download/v0.28.0/SHA256SUMS)，放在同一目录。以下以完整版为例。原生版将第一行的 full 换成 native 即可。

~~~sh
edition=full
pkg="Sdmflow-0.28.0-linux-amd64-$edition"
grep -F "  $pkg.tar" SHA256SUMS | sha256sum --check - &&
  tar -xf "$pkg.tar" &&
  cd "$pkg" &&
  ./deploy.sh --port 18080
~~~

如果需要读取服务器已有的 CSV 和 GeoTIFF，可在首次部署时将上面最后一行换成 `./deploy.sh --port 18080 --data /srv/sdm-data`。请使用单独的研究数据目录，程序将其只读挂载。也可以在浏览器中直接上传。

服务默认只监听服务器回环地址。远程使用时，在自己的电脑上打开 SSH 端口转发，将 `user@server` 换成你的登录地址。

~~~sh
ssh -N -L 18080:127.0.0.1:18080 user@server
~~~

在受信的服务器终端执行 `docker exec sdmflow /opt/sdmflow/sdmflow-server token` 获取令牌，再访问 [http://127.0.0.1:18080](http://127.0.0.1:18080)。同一实例的令牌可以访问整个工作区。请勿把令牌写入 URL、公开日志或 Issue。不同课题组需要隔离权限时，建议分实例、分工作卷部署。

## 用内置示例完成一次分析

1. 打开「欧洲冷杉」示例。核对 234 条发生记录和 3 个环境变量。
2. 进入「工作流」，检查可达区和采样规则。运行核查，查看各折的训练、验证和排除记录。
3. 先用 GLM 与 SRE 训练。若只希望评估分折效果，可选择「仅验证」，它不会拟合全量模型。
4. 在「结果与地图」中查看折外评价、收敛提示和预测图层。可逐像元取值，按阶段下载结果，或保存工程版本。

![工作流页展示工程数据、区域编辑、采样核查、空间验证、候选优选及训练制图](docs/screenshots/v0.28.0/workflow.png)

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

## 数值口径与已知限制

- 新建工程的原生 MAXNET 默认开启自适应重启，上限 5,000 步。旧工程按保存参数恢复。另有 glmnet 参考路径供对照，它使用独立的正则化路径与停止判据。
- MAXNET 的 AICc 需要明确、可比的等权训练背景域。不要跨训练子集或不同背景域比较 AICc。内层调参分数不能代替独立验证。
- 逐折缓冲排除仅影响相应外折。多折全量拟合仍使用全部有效样本，当前不能同时启用逐折缓冲和 AOA。
- 原生计算参考了 biomod2、ENMeval、blockCV、SDMtune、flexsdm、Wallace、CAST、maxnet 等工具的方法。算法、软件包版本和参数口径会影响输出。参考配置通过统计筛查也不代表每一个预测值都相同。

v0.28.0 的发布前验收通过了 500 个 Rust 测试和 53 组浏览器及接口检查。联合试验用基础 R 复算分折角色、环境筛选、遗漏率与 16 个 MAXNET 候选的排序。详细条件见 [工作流复测](validation/v028/README.md)、[R 包对照](validation/v027/README.md) 和 [历史集合口径](validation/v026/README.md)。

## 升级与开发

升级前先等待任务完成，记录并备份工作卷。保留旧容器供回退，避免两个实例同时写入一个工作卷。容器更换、端口设置和数据目录的处理方法见 [Linux 部署手册](packaging/linux/README.md)。

- [服务器架构、构建与 API](docs/server.md)
- [历史 Windows 桌面版](README.windows-0.24.md)
- [全部发布与下载](https://github.com/Li-PhDBio/sdmflow/releases)

如需报告问题，请附上版本、响应类型、算法配置、错误编号及可公开的最小复现数据。请先移除访问令牌、私有服务器地址和敏感物种坐标。
