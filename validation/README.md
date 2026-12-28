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

## 多响应与打包验收

- 在全新工作目录运行 nonbinary.R，依次拟合计数、相对丰度、丰度的 GLM 和两种分类响应的 CTA。用 compare_nonbinary.py 指定软件路径和该目录，检查 144 个样本的全数据与折外预测。脚本使用固定随机种子与四折方案。分裂阈值相等时的类别归属有独立回归测试。
- 使用 acceptance.py 指定完整版 Sdmflow.exe 与 real_data.R 生成的目录。清空子进程的外部运行时路径，运行 14 个模型、两套环境层、导出、重新加载和复投影。将重新投影的单模型、概率、过滤、二值和外推掩膜文件与初次运行的文件逐一做 SHA-256 比较。这项检查验证了程序内一致性，不能替代与 R 的独立数值对照。

## 分区、集成与性能

- partitions.R 为 6 种样本规模各生成 40 行固定分区。Rust 测试核对完整的四分块分配，对连续分层核对不处于切点且位于环境训练范围内的行。恰好位于切点或观测范围外的记录，两个程序可能采用不同约定。
- reference_run.R 读取 real_data.R 的输入目录，并在第二个全新输出目录中运行 BIOMOD_Modeling、BIOMOD_EnsembleModeling、BIOMOD_Projection 和 BIOMOD_EnsembleForecasting。全数据重训模型没有独立验证成绩，参考端需要明确以校准成绩选择这些模型。check_ensemble.R 的两个参数为该输出目录和原生结果目录。检查 mean、median、EMcv、EMciInf 和 EMciSup。连续值容差 1e-6，百分数变异系数容差 1e-5，取整置信区间逐值一致。
- response_matrix.py 使用 nonbinary.R 的输出，对 38 种额外响应与算法组合检查分值范围、有限性和导出。这个矩阵不证明各组合与参考程序数值等价。
- benchmark_windows.py 依次接收 Windows 可执行文件、独立参考环境的 Rscript.exe、已生成 comparison.json 的输入目录和空目录。程序启动四轮独立进程，交替执行顺序。首轮单列，后续三轮取中位数。记录进程耗时、峰值工作集、进程 I/O 计数、退出时的结果总大小及临时目录逻辑字节的采样峰值。临时目录按约 25 毫秒采样，短暂文件可能漏测。包含运行时加载和启动成本，不等同于算法内核耗时或物理磁盘流量。两端均使用相同的输入栅格、五折、GLM 和 SRE，结果格式和中间文件保留策略存在差异。不得外推为其他数据规模的提速承诺。

## 0.8.0 新增核验

下列参考脚本限独立验证环境。每个输出目录应新建且为空。Python 使用 3.11 或更新版本并启用断言。GuloGulo 基准目录由 real_data.R 生成，情景参考目录由 reference_run.R 生成。验证时保持源 CSV、变量顺序、折号和种子一致。

1. 运行 metric_reference.R 并传入空目录。按文件名核对生成的 metric_inputs.csv 和 metric_scores.csv 与 fixtures 下的两个样例。执行引擎 biomod 测试，检验 8 组分布、16 项指标、三种固定阈值与一次阈值搜索，绝对容差 1e-8。SRE 的二元参照编码仅允许一套完整的 0 与 1 或 0 与 1000。
2. fold_reference.R 接收基准目录和折参考目录。fold_workflows.py 接收应用程序、基准目录和折运行目录。check_folds.R 接收基准目录、折参考目录和折运行目录。核对 190 项并写入 comparison.csv。针对二元折集合模型的三种分组检查两期掩膜、均值、中位数、置信区间、变异系数、投票和加权均值。SRE 单独成组时另查加权图层全为 NoData。
3. analysis_reference.R 接收情景参考目录和分析参考目录。check_analysis.py 依次接收应用程序、基准目录、分析参考目录和新的分析输出目录。曲线预测容差 1e-6，参考表中取整后的预测容差 0.000501，原始标签与残差恒等式容差 1e-12。按输入行编号统计标签冲突，避免按观测类别排序造成误配。
4. abundance_reference.R 接收新的丰度参考目录和算法名列表。先运行 GLM CTA MARS GAM RF GBM XGBOOST。check_abundance.py 接收应用程序、丰度参考目录、新的本地工作目录和相同算法列表。DataSTOC 保持每个样点的两期记录同折。GLM 和 CTA 逐值比较，其余算法比较全数据与留出数据的相关系数及 RMSE 相对差。缺失结果直接报错。
5. 默认 DNN 参考应与受控验证分开。abundance_network.R 接收含 stoc.csv 的丰度参考目录和新的网络参考目录，使用训练折标准化、显式损失及固定结构，核查参考后端实际参数。成功完成 18 个拟合后生成 controlled.txt。使用 check_abundance.py 指定网络参考目录并单列 DNN。所有模型的阈值见 docs/compatibility.md。
6. windows_offline.ps1 在不需要开发工具的 PowerShell 会话中接收 Application、Data 和 Output 三个路径，分别指向已安装程序、GuloGulo 基准目录和不存在的输出目录。仅向子进程提供 Windows 基本环境及本地临时目录。清空 PATH 后检查 14 个算法、逐折模型目录、输出摘要、逆序图层重载、重组及源文件摘要。脚本不修改主机的网络或持久环境设置，执行本脚本不能等同于独立干净系统或物理断网验证。

## 0.8.1 二元抽样复现

用 biomod2 4.3-4-9 和 dismo 1.3-16 在空目录运行 sampling_reference.R，单个参数为该空目录。输出 sampling.csv 包含 216 组 K 折、216 组随机留出和 72 组二元向量抽样的预期行归属。引擎测试逐行比较整个向量。bm_CrossValidation 的随机留出按类别取整，bm_SampleBinaryVector 的训练总数另行确定，不能互换。

real_sampling.R 接收 real_data.R 生成的目录及空的结果目录。check_sampling.py 接收主程序、同一基准目录、抽样参考目录及工作目录。使用三组种子、三次重复和三种方法。每次按 source_row 逐条检查 2,488 条记录，任何不匹配都使测试失败。二元向量抽样每次必须显式传入 seedval。仅在函数外调用 set.seed 无法固定参考函数内部的自动设种行为。

## 0.9.0 模型配对、诊断及运行环境

对照程序使用 Python 3.11 以上版本并启用断言。R 参考计算必须在独立的空目录生成，所有源数据保持只读。这里的 R、Python 和 PowerShell 是验证工具，软件本身不调用这些程序。

### DataSTOC

1. 在同一验证工作目录下新建两个空子目录 four 和 controlled。four 名称可替换，第二个目录应保留 controlled 名称。stoc_reference.R 的第一个参数是 four 目录。可选的第二个参数用逗号指定响应类型，此后的参数为算法名列表。对每种类型的 5 折及全数据拟合导出模型、逐行参考预测、指标和实际生效的 R 参数。失败的调用会以非零状态退出，同时保留已成功的其他结果。
2. stoc_paired.R 依次接收 four 和 controlled，另可用后续参数分别选择响应类型。该脚本用按训练集标准化的 cito 网络进行验证，分类 XGBOOST 的输入使用 0 起始数值标签直接验证 xgboost 后端。完整保留上一步中高层接口失败记录。
3. 执行 `python check_stoc.py <程序> <four> <工作目录> --modes profile linear`。这会逐一检查 38 个组合及 4 种一次项 GLM。检查判据见 docs/compatibility.md。再运行相同脚本并把模式改为 `--modes default`，默认值差异和参考数据缺失均应记录，不能替换为配对分数。summarize_matrix.py 依次接收两次输出目录，复核预期组合与预设阈值后生成 Markdown 表格。
4. 保留两次运行的 scores.csv 和 failures.json。测试按 source_row 确认行号、响应、环境值和折号，合并同一编号的折外预测后与参考匹配。原始数据和大模型文件不随源码分发。

### 校准及离线环境

- scaling_reference.R 接收 GuloGulo 基准目录和空的校准参考目录。逐个外折仅传入训练记录并使用独立的全拟合对象。check_scaling.py 依次接收程序、基准目录、校准参考目录及工作目录。核对每折实际正负权重、训练数、Probit 系数及预测，预测误差上限 1e-6。
- compare_models.py 在算法列表中支持 `--profile`。预设和手动模式分别验收，不覆盖既有输出。
- windows_gui.ps1 接收 Application、ExpectedHash 和 Output 三个参数。脚本仅检查本次启动进程所拥有的隐藏 Sdmflow 窗口，测试导航、选项切换、重置、ODMAP 字段和关闭。验证端的 window_probe.cs 由 PowerShell 载入，安装包无需 C# 开发工具。
- large_grid.R 先以 `prepare <GuloGulo 基准目录> <空的测试目录> 48` 生成放大输入。large_grid.py 接收主程序、compare_real.py 生成的模型目录和测试目录。使用 `check <同一模型目录> <测试目录> 48` 再运行 large_grid.R，逐条带核对所有图层、空间范围、有效掩膜和缺失值。建议预留至少 2 GiB 工作空间。

## 0.10.0 采样、空间分区与分组建模

以下参照脚本均使用固定版本 biomod2 和 terra。第一个参数为 real_data.R 生成的 GuloGulo 输入目录，第二个参数为该项验证专用的新空目录。核验端使用安装后的 Sdmflow.exe，并保持 Python 断言启用。

| 参考脚本 | 核验脚本与位置参数 | 核验对象 |
|---|---|---|
| background_reference.R | check_background.py 程序、基准目录、抽样参考目录、工作目录 | 28 组背景点，含距离上下限、SRE、掩膜、2 倍和 3 倍聚合 |
| level_reference.R | check_levels.py 程序、分类参考目录、工作目录 | 分类水平代表点、优先列、手工选择及无可用负样本的处理 |
| spatial_reference.R | check_spatial.py 程序、空间参考目录、工作目录 | 58 个空间和环境设计，包含逆序、切点并列、梯度边缘和单一类别验证折 |
| pa_workflows.R | check_pa_workflows.py 程序、基准目录、分组参考目录、工作目录 | 伪缺失点与交叉验证联动、掩码合并、指定各算法的背景组、模型预测和评分 |

large_background.R 接收基准目录、large_grid.R 生成的扩展网格目录和新参考目录。check_large_background.py 接收程序、基准目录、扩展网格目录、参考目录和工作目录，检查每组 5,000 个像元编号及输入摘要。

重复组编号顺序按原始请求保存。与 R 对照时，先对同规模的背景组建立列映射。赋值表在所有组的联合像元维度上比对，预测表按组内局部行号和实际像元关联。引用所有记录的验证掩码时不把 NA 转换成训练或留出。空间分区核验既比较掩码，也分别计算每折的类别构成并检查能否训练。训练资格不合格的分区以仅核查模式保留。

新增 [rstar 0.14.0](https://github.com/georust/rstar/tree/8094985a951e62ba6a5e9db4ee2efde2a674f11a) 的来源归档由 Cargo.lock 固定。该 crate 归档不含仓库根目录的 MIT 文本，打包脚本另外检查并附入 packaging/third-party/rstar-0.14.0-LICENSE-MIT。对照文件为同提交的 [LICENSE-MIT](https://github.com/georust/rstar/blob/8094985a951e62ba6a5e9db4ee2efde2a674f11a/LICENSE-MIT)。

## 0.10.1 工程迁移

执行 `python check_portable.py <程序> <GuloGulo 基准目录> <工作目录>`。脚本在新的验证目录内复制测试输入，只对该副本执行移动及损坏测试。导出后将原输入副本改名，在中文路径中重算并验证当前和未来栅格、逐行样本结果及逆序输入下的模型复投影。独立集成测试 portable.rs 另检查单次、批量、仅核查、再次导出、非清单文件排除和拒绝覆盖。

使用 `Sdmflow.exe --portable <已核验结果目录> <新目录>` 导出。仅可对自己生成或可信的工程执行，因为复制操作会读取工程记录的源文件。子任务内的历史配置仍保留来源路径，迁移后应打开最外层 project.json。

## 0.11.0 投影输入

在空目录运行 projected_inputs.R，向脚本传入该空目录路径。该脚本生成三组可复现的受控测试网格。check_projected.py 的参数依次为程序、测试网格目录和工作目录。check_projected_output.R 的两个参数分别为测试网格目录和 Python 验证脚本第一行打印的输出目录。以 terra 对目标像元中心和栅格边界独立核验。连续值容差 1e-7，分类值与缺失状态必须完全相同。

真实数据部分先运行 real_crs.R，传入 GuloGulo 基准目录和单独的新空目录。使用 check_real_crs.py 依次指定程序、基准目录和新生成的投影数据目录。只使用两幅环境层共同有效的样本，要求提取误差小于 1e-8，折外 GLM 预测绝对差小于 1e-6。

## 0.11.1 全分区与模板验证

向 projected_inputs.R、check_projected.py、check_projected_output.R 分别追加最后一个参数 `all`，即可生成并检查 3857、32601 至 32660、32701 至 32760。三个脚本必须使用同一组目录。各分区测试位置按分区号确定，南北半球纬度不同，每个测试均包括最邻近、双线性、分类掩膜、自动目标网格和严格模式拒绝。

高纬度碰撞回归另用第一版较粗的受控图层。生成粗网格时，向 projected_inputs.R 传入新的空目录，第二个参数使用 `coarse`。check_template.py 接收程序、包含 32622 子目录的粗网格根目录和独立工作目录。测试确认自动目标网格拒绝冲突标签，显式模板的 437 条记录保持原位置，模板不进入预测变量，并能完成跨情景范围对比、工程迁移和模型复投影。

## 跨 180° 和经度范围验证

在隔离目录中运行，R 端使用 terra，Python 保留断言。参数依次如下。

1. 为 dateline.R 提供新建的空目录。将程序路径、这个目录和可写工作目录传给 check_dateline.py。记录输出首行的运行目录。
2. 将原对照目录和运行目录传给 dateline_output.R，核对四个分区的自动网格、最近邻与双线性结果和缺失范围。此组为受控几何测试。
3. 将 real_data.R 的 GuloGulo 数据目录及另一个新建空目录传给 rotate_longitude.R。将程序路径、原数据目录、换算后目录和可写工作目录传给 check_rotation.py。脚本检查像元编号的平移、其余逐行字段及两个时期的统计。

## 多层优先掩膜

将 real_data.R 对应的真实数据目录（含 presences.csv 及 current/bio11.tif）和新建的空目录传给 mask_reference.R。脚本按温度划分类别，按经纬度和类别构造两张掩膜，调用锁定版 bm_SampleFactorLevels 的数据框接口生成参考像元。第一张东部掩膜特意排除第六类，用于检验第二张掩膜接续选择的行为。此处检验抽样逻辑，分区不代表物种的生态偏好。

将程序路径、上一步生成的目录和可写工作目录传给 check_masks.py，使用三个种子分别测试正序、反序和无掩膜。测试逐一比较 background.csv 中来自栅格的像元编号，并要求反转优先顺序能改变选择。Rust maps 测试还核验 NoData、异常值、重复路径和迁移后重放。

## 六个物种与非二元交叉验证

- real_data.R、compare_real.py 和 check_projection.R 都可在原有参数后加同一个物种列名，默认 GuloGulo。可用列还包括 ConnochaetesGnou、PantheraOnca、PteropusGiganteus、TenrecEcaudatus、VulpesVulpes。每种使用独立的新目录，按上述顺序调用。第二步另将原生 range.json 的标量写入结果目录旁的同名 -range.csv，第三步与 bm_RangeSize 逐字段核对。百分比以参考包保留三位小数为准，计数必须完全相同。
- spatial_nonbinary.R 接受 stoc_reference.R 生成的五类数据根目录和新的分折目录。保存各随机种子下的重复分折矩阵，另生成与响应无关的温度分区和湿地分类预测变量。空间分块直接使用 bm_CrossValidation。经纬度与环境梯度在 bm_CrossValidation_strat 和 bm_CrossValidation_env 中传入逻辑子集。HIGHLEVEL 另记录高层调用是否与子集法一致，保留不一致项。
- check_split_nonbinary.py 与 check_spatial_nonbinary.py 各接收程序、五类数据根目录、分折目录、可写工作目录。要求 Python 启用断言。比较每行的每个训练标记，同时验证不能训练的空间设计仍能用于数据核查。
- split_models.R 接受五类数据根目录、分折目录、全新模型目录。以显式训练掩码和全数据列拟合 CTA。check_split_models.py 接受程序、五类数据根目录、模型目录、可写工作目录。对照全数据及留出行的预测，数值响应容差 1e-6，分类响应要求完全相同。第二次重复另从保存的工程运行并比较样本表、训练表。这里检验固定算法和随机划分的实现，评估不同年份的泛化能力须另按样点分组。

## 丢失输入后的恢复

check_portable.py 接收主程序路径、real_data.R 输出目录和可写工作目录。测试使用输入副本，分别恢复外部原始文件全部移动的工程，以及同时缺少一个输入目录并损坏另一张输入栅格的迁移副本。按文件内容倒序提供不同时期的同名图层，同时更改观测表文件名。两个副本均重拟合并重载模型投影。检查错误备份、模型变化、已存在目标和未完成目录清理。Rust portable 测试另覆盖批量工程、核查工程、取消、中途缺少文件、独立验证表和嵌套目录保护。

## 异常退出后安全重跑

向 large_grid.R 的 prepare 和 check 传入相同放大倍数（本次为 64）。准备完成后运行 `large_grid.py <主程序> <原模型目录> <测试目录> --interrupt`。仅在新的验收目录中使用此选项。脚本在首次写出至少 32 MiB 栅格时终止自己启动的投影进程，检查源文件摘要及最终目录，随后按原参数重跑并核对产物清单。第一次的临时目录保留作验收证据。再运行 large_grid.R 的 check 独立比较各图层。此处测试进程强制退出，不是物理断电试验。

## Bigboss 与二元提升模型

1. 先用 real_data.R 生成 GuloGulo 基准。将这份基准的路径、新的空参考目录、算法名称依次传给 bigboss_reference.R。算法为 GLM、CTA、SRE、MARS、GBM、RF、RFd、XGBOOST，按空格分隔。脚本对 BIOMOD_Modeling 设置 OPT.strategy 为 bigboss，五折和全数据共六次拟合。保留控制台警告、各次预测与选树记录。
2. 将主程序、基准目录、上一步的参考目录和可写工作目录传给 check_bigboss.py。省略算法名称时会检查全部八种。输入相同、权重均为 1，依据源行和折号收集每条记录的留出及全数据预测。SRE 要求完全一致。GLM、CTA、XGBOOST 针对三位小数的参考输出按最大绝对误差 0.000501 验收。0.17.0 起 RF、RFd 改为逐点完全相等，GBM、MARS 的每项预测相关系数须至少为 0.90，AUC 绝对差须不超过 0.03。除比较预测外，重载种子 42 的各个单模型并检查 4 张输出图的文件摘要。
3. 另用 real_models.R 生成普通 XGBOOST 参考，再运行 compare_models.py，末尾传入 `--profile XGBOOST`。三组种子的折外概率须逐行满足同一舍入误差上限。分箱算法参考 [XGBoost 树方法说明](https://xgboost.readthedocs.io/en/stable/treemethod.html) 以及 CRAN 3.2.1.1 源码中对[加权分位数](https://github.com/cran/xgboost/blob/3.2.1.1/src/src/common/quantile.h)和[数值分箱](https://github.com/cran/xgboost/blob/3.2.1.1/src/src/common/quantile.cc)的实现。原生代码使用 Rust 计算加权秩。此处未将 R 包或其动态库加入安装器。
4. check_legacy_forecast.py 接受当前主程序、上一版 acceptance.py 创建的单次验收目录和可写工作目录。按相反顺序传入相同图层，不重训，比较全部 57 张 GeoTIFF 摘要，并检查旧模型目录的文件清单和内容未变。
5. check_gbm_isolation.py 接收主程序、GuloGulo 基准目录和可写工作目录。只改变第一折测试标签，重新训练后要求该折 GBM 的内部损失、入选轮数及序列化模型值相同。另要求入选轮数小于上限，且验证结果和全数据拟合确实发生改变。

## 随机森林参考训练

参考环境为 biomod2 4.3-4-9、randomForest 4.7-1.2。抽样、节点生长与投票顺序的行为核查参见 [randomForest 分类接口](https://github.com/cran/randomForest/blob/4.7-1.2/src/rf.c)、[分类分裂](https://github.com/cran/randomForest/blob/4.7-1.2/src/rfsub.f)、[回归树](https://github.com/cran/randomForest/blob/4.7-1.2/src/regTree.c) 和 [R 的索引排序](https://github.com/wch/r-source/blob/trunk/src/main/qsort-body.c)。参考包采用 GPL 许可。Rust 引擎不加载 R，不打包这些后端。锁定的后端版本仅在独立验证环境中使用。

1. forest_reference.R 接受新建空目录，构造确定性数值表，生成 forest_votes.txt 和 forest_regression.txt。与 fixtures 中同名文件逐行对照。前者覆盖二元 RF、等量分层、非均匀权重和三分类，后者覆盖整数、分数和加权回归。用 `cargo test --offline --locked -p sdmflow-engine --lib trees::forest::tests` 重放这些输入。
2. 对 GuloGulo 分别运行 real_models.R 和 bigboss_reference.R。每个脚本依次接收 real_data.R 基准目录、新参考目录、RF、RFd。森林分支通过 terra 直接读取原始栅格值，以避免 CSV 截断改变分裂边界。用 compare_models.py 的 `--profile RF RFd` 和 check_bigboss.py 的 `RF RFd` 分别生成两组原生结果。输出目录见前者的 Results 行和后者的首行。
3. check_binary_forest.py 依次接收基准目录、普通参考目录、Bigboss 参考目录、普通原生结果目录、Bigboss 原生结果目录。对每个样本核对 5 个折模型和一个全数据模型的投票数、分组、原始概率和参考预测。
4. forest_stoc.R 接收 stoc_reference.R 的五类响应根目录、新输出根目录和响应名称列表 `count abundance relative ordinal multiclass`。脚本把同一份数值按 17 位有效数字写回新目录并检查读回值。运行 check_stoc.py，指定该新目录为输入，传入 `--modes profile --models RF`。最后将参考目录和原生结果目录传给 check_forest_counts.py，可再附实际运行的响应名称列表。
5. 回归检查所有分折和全数据预测，绝对容差 1e-10。多分类与有序分类逐类别比较整数票数，要求每行合计 500 票、标签属于最高票类别，并单列并列最高时双方选择不同标签的数量。该检查不把并列处理记录为完全相同的最终类别。

## 0.18.0 DNN 复核

1. 使用 stoc_reference.R 产生的五类响应目录。selu_reference.R 接受新空目录，生成 selu_predictions.csv。对应 Rust 测试为 cito_selu_cpu_tracks_both_optimizers_and_automatic_batches。
2. dnn_sensitivity.R 依次接收响应目录和新输出目录，固定同组随机种子，只调整学习率，检查相同模型矩阵。summary.csv 保留失败折。此项使用 biomod2 单次多折调用。
3. dnn_fold_reference.R 接收响应目录、新输出目录、响应列表 count abundance relative ordinal multiclass。分折独立初始化 torch 随机种子，种子等于工程种子加折号，全数据折号为 0。
4. 运行 `python check_stoc.py <Sdmflow.exe> <响应目录> <可写工作目录> --cito <逐折参考目录>`。程序强制执行全部七组拟合的折外与全数据检查，核验训练参数，恰好 14 项且全部通过才返回成功。不可关闭 Python 断言。
5. check_018_projects.py 接受 0.17.0 程序、0.18.0 程序、旧版 acceptance.py 输出的单次验收目录和可写目录，检查双向兼容边界与异常退出。check_legacy_forecast.py 单独核查已有模型重放。

## 0.19.0 数值与安装复核

各命令按下列顺序传参。生成参考文件使用单独的可写数据副本，原始科研资料只读。Python 验证脚本依靠断言检查结果，请勿使用 -O。实际结果和已知差异见[兼容性记录](../docs/compatibility.md)。

1. 在含 real_data.R 生成的 GuloGulo 模型归档的验证副本中运行 grouped_reference.R，依次给出数据副本目录、空白参考输出目录。check_grouped.py 依次接收程序、同一物种数据目录、参考输出目录、可写验证目录。核查目标值、均值、样本标准差、置换和批次统计。
2. 对 GuloGulo、PantheraOnca 分别运行 binary_cito.R，依次传入带 observations.csv 和 current 子目录的物种目录、空白参考输出目录。默认使用 42、314、2718 三个种子。需要 biomod2 4.3-4-9、cito 1.2.1 和可工作的 CPU 版 torch 0.17.0。运行 check_binary_cito.py 时依次给出程序、物种目录、相应参考输出目录、可写验证目录。按种子及折号核对样本、参数、预测和 AUC。五种非二元响应沿用 0.18.0 的 check_stoc.py --cito。
3. 在 Windows 上运行 benchmark_fits.py，依次给出程序、GuloGulo 数据目录、可写验证目录，并指定 `--workers 1 2 4 8 --repeats 3`。timings.csv 记录新拟合和缓存续跑的进程耗时、峰值工作集、读写量和校验文件数。对旧版程序可单独传入 --legacy。
4. 安装后执行 windows_gui.ps1 核对控件，windows_offline.ps1 增加 `-Workers 4` 检查并行拟合、独立运行时路径、评分与重载。check_legacy_forecast.py 和 check_portable.py 分别验证历史模型和迁移后的工程。单机环境变量隔离不能证明全新断网系统也通过。

## 0.20.0 原生窗口复核

运行 windows_gui.ps1，指定 -Application 指向待测程序，-ExpectedHash 使用构建后记录的 SHA-256，-Output 指向新的可写目录。脚本只操作自行启动进程的 SdmflowDesktop 主窗口。验证五个主页面、144 个原控件、滚动、参数来源、评分选项、重置、并行设置与 41 项 ODMAP 字段。Rust 桌面测试另外核对多尺寸布局、跨工程内容切换、CSV 预览与只读评分。

窗口控件测试和实际模型运行分别记录。用 windows_offline.ps1 -Workers 4 验证含 MAXENT 的安装版。比较旧版本输出时单独核对 ODMAP 的软件版本行。版本元数据的预期变化不能用来忽略样本、参数和预测文件的差异。

## 0.21.0 滚动和地图检查

运行 Rust 工作区测试，覆盖静止与滚动状态的实际绘制、拖动范围、不同 DPI 的滑块几何、地图布局、采样上限和指向点换算。再运行 windows_gui.ps1 与 windows_offline.ps1 复核完整程序。

交互检查使用独立桌面和本轮程序副本。对主页面、ODMAP、只读文本、集成指标、调参指标和 ODMAP 长列表分别记录起始位置、滚动后的位置、停止时的颜色及捕获归属。保持按下超过淡出时间，滑块应持续可见。松手后检查拖动结束和焦点切换。弹出列表松手后仍应保持展开，Esc 保留旧选择，正常点击可选中新的项目。

使用已有结果图层分别在普通窗口、小窗和矮窗检查地图。对比原始 GeoTIFF 的仿射参数、行列号、经纬度、像元值与窗口读数。浏览器另按浅色及深色偏好检查新报告，验证正文无整页横向滚动，并保留宽表格本身的横向浏览能力。

## 0.22.0 公开数据教学工程

应用内的 CHELSA 工程由 Rust 编译进程序。创建副本、运行、查看地图和报告均不需要额外的工具。以下内容用于维护数据快照及复验。

### 输入与引用

- [GBIF 物种 2685484](https://www.gbif.org/species/2685484) 的 *Abies alba* Mill.。记录来自 Biologiezentrum Linz Oberoesterreich (2024)，[ZOBODAT](https://doi.org/10.15468/ynjblx)，CC0 1.0。2026-12-28 通过公开检索 API 获取 1998–2000 年奥地利人工观测。详见[请求、筛选统计及原文件摘要](../examples/abies-alba/sources/provenance.json)。使用的是原数据集 DOI，没有为分页结果申请独立下载 DOI。
- [五列快照](../examples/abies-alba/sources/gbif.csv) 按 gbifID 整数排序。复验时可用保存的 occurrence_query 依次追加 offset 0、300、600、900、1200，核查 1,466 个不同记录号、物种、坐标、年份、不确定性及各条许可。上游会继续更新，重建本版以仓库快照为准。
- [CHELSA 生物气候变量](https://www.chelsa-climate.org/datasets/chelsa_bioclim)，2.1 版，CC0 1.0。数据引用 [Brun 等，2022](https://doi.org/10.16904/envidat.332)，方法见 [Earth System Science Data](https://doi.org/10.5194/essd-14-5573-2022)。从来源清单所列的三个 URL 获取文件并在输入目录命名为 CHELSA_bio1.tif、CHELSA_bio7.tif 和 CHELSA_bio12.tif。按元数据乘比例加偏移后，对 2 × 2 个 30 角秒像元求平均值。取 150 × 120 的 1 角分网格。
- 边界为 [Natural Earth 公共领域](https://www.naturalearthdata.com/about/terms-of-use/) 的 1:10m Admin 1，V5.1.1。使用 ne_10m_admin_1_states_provinces.zip 中 ISO 3166-2 代码 AT-4 的多边形，按像元中心判定。两套输入均按定位不确定性从低到高、再按 gbifID 从小到大做同格去重。像元按行列排序，保留原始观测坐标。
- 可选 [WorldClim 2.1 BIO 2.5 角分](https://www.worldclim.org/data/worldclim21.html) 仅供用户本地按[条款](https://worldclim.org/about.html)使用。引用 [Fick & Hijmans，2017](https://doi.org/10.1002/joc.5086)。worldclim-import 目录仅收录基于 Natural Earth 的边界网格、相应的 GBIF 数据、工程配置、文件名及校验信息。禁止将本地生成的 WorldClim 栅格副本加入本仓库或安装包。

### 重新生成和检查

用隔离的 Python 3.14、numpy 2.5.5、rasterio 1.5.2 和 pyshp 3.2.0 运行 build_example.py，参数依次为上述原始输入目录和新的输出目录。添加 --worldclim 时另需本地保存的官方 wc2.1_2.5m_bio.zip，输出须留在仓库外。可用 --template 另指一个空缺路径来重建无气候栅格的导入模板。核对地理变换、有效值、无数据掩膜、观测行序和摘要，不能仅按文件大小判断。不同 GDAL 版本可能改变 TIFF 封装字节。

- 运行 cargo test --locked -p sdmflow-desktop --test example，检查拒绝覆盖、移动复用、训练、重载与重投影。只对新的空缺路径使用 --example 输出目录。
- 使用 --example-worldclim 原始图层目录 输出目录 时，原件限官方 2.1 版 2.5 角分 BIO1、BIO7 和 BIO12 三个解压后的 TIFF。输入文件 SHA-256 必须匹配模板。程序只读取原件，在新目录中生成小图层。不同来源的普通工程请使用“工程数据”页导入。
- 核查和训练命令分别为 --prepare 工程文件 新核查目录、--project 工程文件 新结果目录。检查折外预测、随机背景点不与出现点重复、分折完整性及各样本的环境变量值，最后用 --forecast 重载比对投影。完整的[版本核验范围](../docs/compatibility.md)按构建记录。

## 0.23.0 复核

1. 运行 audit_interfaces.py 并传入锁定的 biomod2 源码根目录。核对 114 个导出名称和 26 组参数表。默认只比较，传入 --write 才改写参数清单。结果冻结在 0.22.0。
2. 在工作区运行 cargo test --locked --workspace。桌面测试 ensemble_rules.rs 涵盖多规则、空组、权重、成员贡献、外部评分、批次校验、迁移、相对路径、变量泄漏和 MAXNET。end_to_end.rs 检查带比例、偏移和无数据值的等价投影。引擎测试同时覆盖旧权重回读、并列权重与零权重。
3. 运行 fold_workflows.py，依次传入完整程序路径、含 observations.csv 及 current 和 future 的二元基准目录、空白运行目录。固定 GuloGulo 数据和折表，使用 fold_reference.R 已生成的对照目录。保留单次与多次筛选的所有配置。
4. 将二元基准目录、参考目录、运行目录依次传给 check_folds.R，默认对照正式图层，产生 comparison.csv。0.23.0 在此口径有 18 项未通过，脚本按设计非零退出。第二次在最后附加 --reference-layers，只将 EMca 与 EMwmean 的比较目标分别改为 reference_committee 和 reference_weighted，另存 reference-comparison.csv。两份结果均须留存，误差门槛和缺失值规则相同。两套检查的其余项目重复，不要相加为 380 个独立对照。
5. 对 MAXNET 核对 metrics.json、convergence_warnings.csv 和报告中列出的迭代状态。用于重组的旧模型没有末次参数变化时为 legacy_unknown。另运行 windows_gui.ps1 和 windows_offline.ps1，独立检查窗口、完整安装、重载与归档。外部验证数据用于筛选时不得报告成独立测试结果。

## 0.24.0 投影复核

运行工作区 Rust 测试以及 [projection.rs](../crates/sdmflow-desktop/tests/projection.rs) 专项回归。输入包含已知变化码的人工格网、同一变量的校准并列、重复情景名、归档校验、成员编号碰撞、单折及多批次模型和预测栈缺失掩膜。

[verify_projection.py](verify_projection.py) 接收桌面程序完整路径和一个尚不存在的验收目录。需 NumPy 与 Rasterio，仅供开发验证。程序首先导出内置欧洲冷杉 CHELSA 工程并训练，然后仅在独立副本上给 BIO1 增加 1°C、2°C。两套人工情景用于软件测试，不能作为气候预估。复用主模型、单折 GLM、全量 SRE，并用已生成的单模型预测栈再次计算。独立复算二值、过滤、各方向变化图与共同掩膜，核对 SHA-256。示例命令在仓库根目录运行。

```powershell
python -B validation/verify_projection.py <Sdmflow.exe完整路径> <新的验收目录>
```

继续保留上一版的分折数值比较。不改变阈值容差，不合并正式输出和参考图层的通过数。命令行安装验证、非二元矩阵以及实际窗口测试分别执行。
