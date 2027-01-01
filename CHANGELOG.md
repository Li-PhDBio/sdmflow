# Sdmflow 版本记录

## [v0.29.0](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.29.0) · 集合建模与生态位模型评价

- 增加 ENMeval 独立任务。支持发生记录与背景表、八种分区或测试设计、三种算法、候选比较、逐折与独立测试评分、零模型、响应曲线、环境相似性与重叠度。模型和输入清单可校验并重放。
- 增加 biomod2 独立评分、阈值与过滤、范围、分层抽样和环境包络工具。训练支持排除缺失环境记录、三态训练掩码和 GLM 公式及双向逐步选择。补齐逐成员训练阈值、共同样本与合并折外诊断、数值型范围变化和可用成员预测栈。
- 模型清单可按算法、背景组、折号、重复及筛选指标查看。记录实际拟合设置、曲线和变量诊断范围、模型文件定位与摘要。MARS 区分满足停止条件和边界饱和。
- 服务器端口与容器内监听端口可以一起或分别设置。支持受管实例的端口迁移、任务保护和失败恢复，继续默认只发布到回环地址。
- 保留与原包不一致的结果和计算依据。旧工程不自动改用参考阈值或参考权重。详见 [0.29 方法](docs/methods-0.29.md)与[验收范围](validation/v029/README.md)。

## [v0.28.0](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.28.0) · 工作流与候选管理

支持地图草稿及短名单随工程恢复、按阶段导出带校验的 ZIP。按外折应用空间缓冲。新增折内 Spearman 筛选、按研究区范围分箱、带种子代表点和环境筛选台账。模型调参可按算法与分折查看、比较、标记及确认回填。详见 [使用说明](packaging/linux/README.md)。

## 0.27.0（随 v0.28.0 发布）· R 包对照与求解器选择

浏览器新建工程默认将 MAXNET 迭代上限设为 5,000 并开启自适应重启。保留历史配置的字段解释。新增 maxnet 参考正则路径、ANN 的 nnet 全批训练和 DNN 的 cito 对照配方。修正二元 GBM 随机抽袋、投票森林根节点权重累加与样条基的选择和剪枝。研究者需区分默认模型和参数对齐模型的预测。详见 [部署手册](packaging/linux/README.md)。

## 0.26.0（随 v0.28.0 发布）· 训练筛选与空间诊断

新增训练分区内变量筛选、MAXNET 多准则选模、半变异函数、可达区编辑、环境分箱与调查强度抽样、多气候模式方差分解，以及可切换边界规则的局部样本密度。集合结果保留精确策略与参考策略差异，旧工程默认计算规则不变。MAXNET 参数页可显式启用收敛复查预设。新增接口沿用同源授权，派生输入与原始文件分开。安装说明见 [部署手册](packaging/linux/README.md)。

## 0.25.0（随 v0.28.0 发布）· Linux 浏览器工作台

复用 Rust 工作流。提供只读服务器目录、流式上传、独立配置和运行版本、可取消队列、按组空间验证、多参数调优、仅验证模式、集合诊断、AOA、质心与分区汇总。部署包提供原生和 Java MAXENT 完整版。详见 [部署说明](packaging/linux/README.md) 与 [开发说明](docs/server.md)。


本页按从新到旧的顺序记录 Windows 桌面重写分支的26 个已发布版本。版本号来自各次提交的 `crates/sdmflow-desktop/Cargo.toml`。点击版本号查看当时的源码，点击版本下方的对比链接检查文件变化。

[使用说明](docs/desktop.md) · [数值验证与已知差异](docs/compatibility.md) · [所有标签](https://github.com/Li-PhDBio/sdmflow/tags)

## [v0.24.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.24.0) · 多指标阈值、批量投影和跨情景变化

- 二值与过滤独立选择 16 项训练指标。保存各个成员和集成的训练截断值，支持表格、栅格、重组及重载。分离的并列最优区间不再误取一个得分更低的中间阈值。
- 新增批量投影页、已有预测栈、成员清单导出及按清单批量执行。支持主模型、全数据成员、分折和集成组。单算法返回自身预测，重用存档时核对成员身份、训练阈值和文件摘要。
- 任意两个栅格情景都能按指定方向比较。生成共同有效像元数、四类变化、近似面积、变化率、逐项变化图、汇总表和离线报告。单列错位、空交集、零基期及有序等级的非零占据统计。
- 解决 [#9](https://github.com/Li-PhDBio/sdmflow/issues/9) 中单目录名导出和恢复失败的问题。修复情景层顺序、栅格阈值边界、单折投票、重复情景键、全量与分折编号冲突和未选成员的缺值污染主图等问题。
- [操作与配置示例](docs/desktop.md) · [兼容性与验证](docs/compatibility.md) · [实际输入与结果复核脚本](validation/verify_projection.py)。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.24.0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/v0.23.0...v0.24.0)

## [v0.23.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.23.0) · 数据完整性与多规则集成

- 支持在一个工程中保存最多 16 条筛选与集成规则。可在原生界面切换、移除、清空和撤销。已有模型可以直接重组。新索引分开显示基准和所选组，每组提供成员、权重、预测、评分、留出范围和跳过原因。
- 修复集成概率可能超过 1、手动投票阈值随筛选指标变化、数值响应衰减失效、部分评分方向及 SRE 加权适用条件。区分正式预测和参考诊断。加强批次工程与归档校验，拒绝重复分数键。
- 修复 GeoTIFF 内嵌比例与偏移被忽略、共享文件被重复计入 512 MiB 上限、情景保留名检查过迟或误拒及同名覆盖。修复迁移后子模型依赖原模板、命令行相对路径结果无法再次打开的问题。
- 将距离稀疏改为可取消的球面索引查询。补充 MAXNET 收敛状态和告警。训练掩码和别名重复列不能进入特征集，启用去重时会检查表格同址冲突。
- 新增 [0.22.0 审计](docs/audit-0.22.md)、[接口参数对照](docs/biomod2-parameters-0.22.md)与[后续计划](docs/development-plan.md)。旧工程迁移建议、安装包摘要和分折参考差异见[验证记录](docs/compatibility.md)。正式预测对照 172/190，指定参考诊断图层对照 190/190。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.23.0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/v0.22.0...v0.23.0)

## [v0.22.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.22.0) · 欧洲冷杉教学工程

- “工程数据”页新增“打开示例”。内置 GBIF 的 CC0 记录、CHELSA 2.1 的三张气候图层和 Natural Earth 州界。按提示选择可写目录后即可离线核查、建模、查看地图和报告。
- “使用本地 WorldClim”可从用户提供的三张官方 2.1 版、2.5 角分图层生成同一物种的第二套练习。此路径不在程序或安装器中附带 WorldClim 栅格。
- 每次练习创建独立副本。工程保存相对路径，并附带记录号、筛选过程、数据引用、操作说明和 SHA-256 清单。命令行新增 `--example` 与 `--example-worldclim`。
- 矮窗优先显示内置入口。结果页区分随机背景点和实测缺失点，标明集成折外汇总的含义，并将完整路径移至任务详情。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.22.0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/v0.21.0...v0.22.0)

## [v0.21.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.21.0) · 自动隐藏滚动条和窄窗适配

- 工作台改用无箭头的圆角滑块，随深浅主题调整颜色。滚动或靠近边缘时出现，悬停和拖动时加宽，停止操作后自动淡出。保留键盘导航、滚轮和拖动定位。
- 配置、帮助、记录预览和 ODMAP 编辑区自动折行。内层滚动到边界时转交外层页面。长下拉列表可拖动浏览，松手后继续选项操作。评分预览按列对齐。
- 地图工具栏在窄窗分行布局，缩放时保持文字和按钮大小。地图图例及图层选择框跟随外观，图层数值和色标保留原样。
- 新生成的离线报告支持浏览器深浅偏好和窄屏布局，宽表格可单独滚动。旧报告不受影响。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.21.0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/v0.20.0...v0.21.0)

## [v0.20.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.20.0) · 原生五页桌面工作台

- 将设计原型接入 Rust 桌面程序，使用 Windows 原生窗口和控件。保留 144 个已有控件的编号、命令行入口和后台建模流程。支持窗口缩放、动态布局、键盘导航、深浅外观、滚动和工程检查器。
- 增加 CSV 拖放与预览、当前配置只读查看、新建工程确认、单次折外评分独立查看、分组统计快捷入口。按响应更新模型可用状态，在固定 cito 模式下标明实际层宽与学习率。
- 解决切换工程后配置、记录预览和 ODMAP 文字仍属于上个工程的问题。批量运行明确区分末次样本和预览与跨次有效评分的均值。
- 修复高 DPI 下等高线背景裁剪、窄窗学习率省略、矮窗编辑框遮挡和键盘导航顺序。地图按窗口尺寸换算绘制与鼠标坐标。
- 补充窗口布局、折外评分、真实 CSV 预览、跨工程文字和基础交互回归用例。完整核验口径见[验证记录](docs/compatibility.md)。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.20.0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/v0.19.0...v0.20.0)

## [v0.19.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.19.0) · 并行拟合、分组统计与结果校验

- 增加并行训练设置，默认 1，上限 8。逐个背景组和验证重复运行，同一任务内的原生拟合可并行。MAXENT 单独运行。保留各任务独立种子和固定归档顺序，修正 Windows GNU 线程浮点精度差异。
- 增加指标说明、逐折评分与置换明细、7 种分组的汇总表和离线图表。在调参中记录指标缺失的候选，保留可用候选。BIAS 按偏离 1 的程度筛选。
- 修复训练表与独立评估表坐标字段不同时漏检重叠样本的问题，统一处理正负零和日界线。重载时核验原始基准图和模板，缺失或损坏时不给出范围变化结论。重组投影时按实际变量顺序记录摘要。
- 补齐两个物种的二元 cito 对照，24 项通过。重跑五类非二元响应的 14 项检查，全部通过。数值误差和可复现范围见[验证记录](docs/compatibility.md)。
- 增加独立测试与界面设计两个项目角色。附带可单独打开的[界面原型](design/desktop/README.md)，当前安装器仍使用 Win32 界面。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.19.0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/v0.18.0...v0.19.0)

## [v0.18.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.18.0) · DNN 训练、逐折参数与缓存校验

- DNN 新增 SELU 和 SGD，可选择 cito 默认学习率或低学习率。固定 cito 结构只跳过 DNN 调参，手动方案仍能搜索宽度。
- 新工程保留手动默认值，Bigboss 暂未设置。修复选择 DNN 方案时跳过二元参考权重默认值的问题。
- 报告展示逐折与全数据实际参数，区分调参前设置。ODMAP 与复现说明补充 DNN 训练方式。
- 加入发散报错、失败清理和跨版本工程测试。0.17.0 打不开 0.18.0 保存的工程。
- 构建时递归跟踪引擎、桌面源码和清单，修改嵌套树模型文件也会使旧缓存失效。
- 14 项低学习率非二元对照均通过。二元 DNN 的 cito 预设没有参考对照。详见[验证记录](docs/compatibility.md)。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.18.0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/v0.17.0...v0.18.0)

## [v0.17.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.17.0) · 参考随机森林与逐样本投票表

- 重写参考 RF 和 RFd 的分类抽样、节点分裂及投票逻辑，修正回归森林的响应中心化和边界处理。
- 新增 RF_votes.csv 和 RFd_votes.csv，可追溯校准前票数、来源行及并列情况。回归边界调整次数写入 metrics.json。
- 同源栅格上 179,136 个二元预测匹配。另核对 108,324 个数值预测和 70,506 组分类票数。最高票并列时有 22 组最终标签与参考不同。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.17.0) · [查看提交 5d91e4a](https://github.com/Li-PhDBio/sdmflow/commit/5d91e4a85f5b87267966b9c26e25a245ba251725) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/513aca63cf26c3fbab7d0a769dd30bc1a02457fb...5d91e4a85f5b87267966b9c26e25a245ba251725)

## [v0.16.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.16.0) · Bigboss 预设与 GBM 内部选树

- 映射 GLM、CTA、GBM、RF、RFd、MARS、SRE 和 XGBOOST 的主要 Bigboss 参数。
- GBM 在外层训练数据内做三折选树并记录轮数。二元 XGBOOST 预设使用最多 256 个分箱。
- 完成 32 项配对比较。MARS 参考拟合有未收敛警告，部分模型的单点预测仍存在差异。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.16.0) · [查看提交 513aca6](https://github.com/Li-PhDBio/sdmflow/commit/513aca63cf26c3fbab7d0a769dd30bc1a02457fb) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/75c0f2f34a89ee501e4d305d583984015ce2d9b6...513aca63cf26c3fbab7d0a769dd30bc1a02457fb)

## [v0.15.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.15.0) · 丢失输入的重新定位

- 支持通过 SHA-256 匹配已移动、改名或损坏的工程输入，允许一次选择多个备份。
- 在新目录重建副本，拒绝内容不符的备份和已损坏的模型，保留原始结果。
- 在大栅格投影中强制终止测试进程，确认未发布半成品。重跑后逐项核对 20 张输出图。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.15.0) · [查看提交 75c0f2f](https://github.com/Li-PhDBio/sdmflow/commit/75c0f2f34a89ee501e4d305d583984015ce2d9b6) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/993cb5c10b17948d6cedd916dd24ddd5f567ae70...75c0f2f34a89ee501e4d305d583984015ce2d9b6)

## [v0.14.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.14.0) · 非二元交叉验证与六物种投影

- 扩展五类非二元响应的参考 K 折和随机留出，修正重复坐标排序、分位数舍入与空间平衡选择。
- 无零值时按响应中位数逐行分组。该口径与锁定版高层接口的部分结果不同，复现旧工程请保留原折表。
- 核对 245 组非二元空间设计，以及 DataSpecies 六个物种的 GLM、SRE 和两期范围变化。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.14.0) · [查看提交 993cb5c](https://github.com/Li-PhDBio/sdmflow/commit/993cb5c10b17948d6cedd916dd24ddd5f567ae70) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/de189b56583679a22d67cb884a0e14158f98ac07...993cb5c10b17948d6cedd916dd24ddd5f567ae70)

## [v0.13.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.13.0) · 分类栅格多层优先掩膜

- 采样页允许按顺序添加最多 32 张优先掩膜，优先为尚未覆盖的类别选择代表像元。
- 掩膜支持最近邻对齐并随工程迁移。优先掩膜只控制抽样顺序，排除区域需另设研究区掩膜。
- 三组种子分别检查正序、反序和不使用掩膜的情况，18 个代表像元与参考一致。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.13.0) · [查看提交 de189b5](https://github.com/Li-PhDBio/sdmflow/commit/de189b56583679a22d67cb884a0e14158f98ac07) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/1c0c9e80d4c6cf19c0c26eea7d0d86bb6945b6fc...de189b56583679a22d67cb884a0e14158f98ac07)

## [v0.12.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.12.0) · 跨越 180° 的网格与全球经度换算

- 跨越 180° 的局部网格保持连续经度，避免被错误展开为近全球范围。
- 支持全球 0–360° 栅格，只有覆盖完整 360° 的经纬度图层才在东西边界间插值。
- 修正跨界空间分层，复核四个边界分区和 2,488 条记录在两种经度表达下的结果。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.12.0) · [查看提交 1c0c9e8](https://github.com/Li-PhDBio/sdmflow/commit/1c0c9e80d4c6cf19c0c26eea7d0d86bb6945b6fc) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/6bb22e9c483e7118e281ba1fea985ec7de5b1008...1c0c9e80d4c6cf19c0c26eea7d0d86bb6945b6fc)

## [v0.11.1](https://github.com/Li-PhDBio/sdmflow/tree/v0.11.1) · 独立输出网格模板

- 允许选择 EPSG:4326 模板固定范围、分辨率和行列数，模板本身不作为预测变量。
- 模板随迁移工程保存，可用于多个情景采用相同目标网格的工作流。
- 核查 Web Mercator 和南北半球 120 个 WGS84 UTM 分区。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.11.1) · [查看提交 6bb22e9](https://github.com/Li-PhDBio/sdmflow/commit/6bb22e9c483e7118e281ba1fea985ec7de5b1008) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/fdcc6c00b5858eba95e96f997376d967d1206dd1...6bb22e9c483e7118e281ba1fea985ec7de5b1008)

## [v0.11.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.11.0) · 投影坐标栅格输入

- 增加 Web Mercator 和 WGS84 UTM 米制栅格的离线读取与坐标转换。
- 按目标像元中心将输入重采样到经纬度网格，覆盖范围之外保留缺失值。
- 用独立投影结果核查像元位置和提取值。支持范围限于已实现的坐标系。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.11.0) · [查看提交 fdcc6c0](https://github.com/Li-PhDBio/sdmflow/commit/fdcc6c00b5858eba95e96f997376d967d1206dd1) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/41c47f07dd367dceccecd8be2c38492067c55513...fdcc6c00b5858eba95e96f997376d967d1206dd1)

## [v0.10.1](https://github.com/Li-PhDBio/sdmflow/tree/v0.10.1) · 可迁移工程

- 将单次、批量或仅核查工程导出为含输入文件的相对路径副本。
- 分目录保存不同情景下的同名图层，并核对输入和结果摘要。未列入清单的私人文件不随副本复制。
- 迁移后可重新拟合并重载模型投影。此版导出仍要求原始文件可读。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.10.1) · [查看提交 41c47f0](https://github.com/Li-PhDBio/sdmflow/commit/41c47f07dd367dceccecd8be2c38492067c55513) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/085f9b05c485cbefe5b9ad9d4c8d709ecbbc818f...41c47f07dd367dceccecd8be2c38492067c55513)

## [v0.10.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.10.0) · 拟合前数据核查与背景抽样

- 新增独立数据核查流程，可先导出样本、训练掩码和分折报告，再决定是否训练。
- 增加纬度加权栅格抽样、距离约束、分类水平覆盖、背景数量向量和聚合。
- 支持为算法指定背景组。合并掩码区分训练、验证和不属于该组的记录。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.10.0) · [查看提交 085f9b0](https://github.com/Li-PhDBio/sdmflow/commit/085f9b05c485cbefe5b9ad9d4c8d709ecbbc818f) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/a1401d5889e21ead0585cf53e79a71ae93086a5a...085f9b05c485cbefe5b9ad9d4c8d709ecbbc818f)

## [v0.9.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.9.0) · 参考参数与折内预测校准

- 按算法解析参考参数，增加目标出现比例和二元 Probit 校准。每折只用该折训练样本估计校准曲线。
- 完善联合分类、Poisson 提升、复杂度剪枝和可复现的 CPU 神经网络。
- 核查 38 个非二元算法与响应组合，分别记录默认配置、配对配置及参考端失败。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.9.0) · [查看提交 a1401d5](https://github.com/Li-PhDBio/sdmflow/commit/a1401d5889e21ead0585cf53e79a71ae93086a5a) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/d3b4fae235b896bf706536aaf39c35e7d0c613a0...a1401d5889e21ead0585cf53e79a71ae93086a5a)

## [v0.8.1](https://github.com/Li-PhDBio/sdmflow/tree/v0.8.1) · 复现二元随机分折

- 增加参考 K 折、参考随机留出和二元向量抽样，区分各方法的取整规则。
- 保存重复序号与随机种子，允许重新打开单次重复并复现其划分。旧工程的随机化选项保持不变。
- 核对 504 个受控划分和 67,176 项真实样本分配。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.8.1) · [查看提交 d3b4fae](https://github.com/Li-PhDBio/sdmflow/commit/d3b4fae235b896bf706536aaf39c35e7d0c613a0) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/da7d797e10018c24712ebfe8641ca7b4a51aaea5...d3b4fae235b896bf706536aaf39c35e7d0c613a0)

## [v0.8.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.8.0) · 折模型归档与交互式地图

- 按折和全数据归档模型，校验输出后可恢复任务、筛选成员和重组预测。
- 增加训练掩码、交互地图和中文 ODMAP 研究信息编辑器，完善离线诊断报告。
- 核查丰度模型、Poisson 分类回归树剪枝、神经网络回归和指标阈值。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.8.0) · [查看提交 da7d797](https://github.com/Li-PhDBio/sdmflow/commit/da7d797e10018c24712ebfe8641ca7b4a51aaea5) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/d9fa659413f5a6f39e49e91ca493e8f2ad92906d...da7d797e10018c24712ebfe8641ca7b4a51aaea5)

## [v0.7.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.7.0) · 显式重采样与有序等级变化

- 增加网格对齐选项，可使用最近邻或双线性重采样。分类变量和掩膜使用最近邻。
- 扩展模型调参范围，增加有序分类跨时期等级变化跟踪。
- 记录配对模型的折外 AUC 和预测相关性，区分整体指标接近与逐点一致。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.7.0) · [查看提交 d9fa659](https://github.com/Li-PhDBio/sdmflow/commit/d9fa659413f5a6f39e49e91ca493e8f2ad92906d) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/ea8ea5b755404d661e5e1ba3b8ffef252b2fcfc5...d9fa659413f5a6f39e49e91ca493e8f2ad92906d)

## [v0.6.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.6.0) · 表格建模、独立评估与分组集成

- 支持直接使用 CSV 中的环境变量列，缺少栅格时也能训练并输出逐行预测。
- 支持独立评估数据和分组集成，可按不同任务组织模型成员。
- 增加双变量响应面和性能对照脚本，便于检查变量组合与运行成本。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.6.0) · [查看提交 ea8ea5b](https://github.com/Li-PhDBio/sdmflow/commit/ea8ea5b755404d661e5e1ba3b8ffef252b2fcfc5) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/0c8daefd37c5fe9e9d96469cde372a5539f6b5c7...ea8ea5b755404d661e5e1ba3b8ffef252b2fcfc5)

## [v0.5.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.5.0) · 六类响应与训练集内调参

- 在二元响应之外增加计数、丰度、相对丰度、多分类和有序分类，按响应类型限制算法。
- 支持重复试验和嵌套调参，使用外层训练集内的分折比较候选参数。
- 增加模型诊断和重载投影，可用已有拟合预测新的环境数据。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.5.0) · [查看提交 0c8daef](https://github.com/Li-PhDBio/sdmflow/commit/0c8daefd37c5fe9e9d96469cde372a5539f6b5c7) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/61f0a929609744447f7e710e583dcd343d580897...0c8daefd37c5fe9e9d96469cde372a5539f6b5c7)

## [v0.4.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.4.0) · 扩展算法与离线 Maxent 组件

- 增加 GAM、MARS、FDA、MAXNET、ANN 和 DNN 后端，扩展非线性响应建模。
- 加入独立的 MAXENT 打包流程，将 Java 运行时与组件一同准备。
- 增加配对测试。MAXNET 与 MAXENT 是两个独立实现，后者需要配套组件。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.4.0) · [查看提交 61f0a92](https://github.com/Li-PhDBio/sdmflow/commit/61f0a929609744447f7e710e583dcd343d580897) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/d115fc1b9cf2a8b056d4f33603579f3abc26d443...61f0a929609744447f7e710e583dcd343d580897)

## [v0.3.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.3.0) · 多模型工程与情景比较

- 增加实测有无数据输入，在 GLM 之外加入 SRE、CTA、RF、RFd、GBM 和二阶梯度提升。
- 可配置研究区掩膜、权重、分折和多期情景，生成集成预测和范围变化图。
- 保留已完成的验证折，减少任务中断后的重复计算。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.3.0) · [查看提交 d115fc1](https://github.com/Li-PhDBio/sdmflow/commit/d115fc1b9cf2a8b056d4f33603579f3abc26d443) · [与上一版本比较](https://github.com/Li-PhDBio/sdmflow/compare/c166b61e4aebf6d4bd5020c7da699e8e17eeff56...d115fc1b9cf2a8b056d4f33603579f3abc26d443)

## [v0.2.0](https://github.com/Li-PhDBio/sdmflow/tree/v0.2.0) · 首个独立 Windows 桌面预览版

- 导入单物种出现点 CSV 和 1 至 24 个对齐的 GeoTIFF，按行读取环境值并输出预测栅格。
- 加入带岭惩罚的逻辑回归、类别平衡权重和五折验证，建立 biomod2 数值对照。
- 移除模拟结果路径。旧原型的模拟输出不能作为研究结果使用。

[发布说明与安装包](https://github.com/Li-PhDBio/sdmflow/releases/tag/v0.2.0) · [查看提交 c166b61](https://github.com/Li-PhDBio/sdmflow/commit/c166b61e4aebf6d4bd5020c7da699e8e17eeff56) · [与原型基线比较](https://github.com/Li-PhDBio/sdmflow/compare/f401295125602393a149bb9b7df734032aa42cd4...c166b61e4aebf6d4bd5020c7da699e8e17eeff56)
