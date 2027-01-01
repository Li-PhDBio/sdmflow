# Sdmflow 0.29.0  方法、接口与边界

运行分析需要一台 Linux x86-64 Docker 服务器和浏览器。模型、地图和工作卷位于服务器。生产镜像不安装 R。常规算法和 ENMeval 的 maxnet、BIOCLIM 由 Rust 实现。完整版通过独立的 Java Maxent 3.4.4 拟合 MAXENT 和 maxent.jar，Rust 解析权重并重放预测。

## 从研究设计选择任务

| 需求 | 工作台入口 | 任务类型 |
| --- | --- | --- |
| 先核对数据、训练掩码和变量 | 核查 | prepare |
| 只需要折外结果，不需要全量模型 | 仅验证 | validate |
| 单模型、伪缺失点、重复训练和集合 | 模型与集合 | train |
| 比较最大熵或气候包络模型的候选 | ENMeval | enmeval |
| 已经有预测列，需阈值、分数、转换或范围统计 | biomod2 独立分析 | biomod |
| 已有模型，改环境或筛选规则 | 使用已保存模型投影或重组 | project 或 assemble |

## 从已有数据开始一次 ENMeval 评估

1. 可上传一张表，1 表示发生记录，0 表示背景点。也可上传独立的发生表和背景表，两个表头使用一致的变量名。没有 species 列时，在 ENMeval 页补充物种名。给定背景并不证明物种在这些位置缺失。栅格模式需要经纬度。若只有发生点，可在有效研究区中抽取背景，记录随机种子、掩膜和抽样规则。
2. 选择 maxnet、Maxent 3.4.4 或 BIOCLIM。maxnet 与 Maxent 的候选是特征类和正则化倍数的笛卡尔积。L、Q、H、P、T 分别为线性、二次、铰链、乘积、阈值，按 LQHPT 顺序组合。BIOCLIM 的 -1、0、1 分别只惩罚低端、两端都惩罚、只惩罚高端。它不产生最大熵模型的 AICc。
3. 选择四向空间分块、棋盘、嵌套棋盘、随机 K 折、留一、用户分组、独立测试或不分区。用户分组从 1 连续编号，背景组 0 表示各折共享。非空间分组使用全背景。分区验证若分别计算训练和留出背景的 AUC，需要每个验证分区都有相应背景点。独立测试表只放发生记录。
4. 先明确比较域。表格使用模型归一化后的原始密度。当前环境为栅格时默认遍历掩膜内共同有效像元，并用其原始密度总和归一。样本数不大于非零参数数加一时不报告 AICc。候选范围、发生样本或背景域改变后，不宜直接比较 AICc 和模型权重。
5. 结果中检查 results.csv、results_partitions.csv、groups.csv、heldout.csv，区分全量训练和留出验证。候选编号由输入顺序决定，与排序分离。自动排序优先用完整候选的 AICc，其次为验证 AUC。没有验证集时才使用训练 AUC 兜底。被用于排序的数据无法再提供独立的最终性能估计。
6. 零模型使用指定候选或推荐候选，按分区抽取训练发生点，每次重拟合并在原留出样本上评价。null_iterations.csv 和 nulls.json 分别给出每次结果与统计量。原包的跨折分母使用各次折间标准差的标准差，同时保留按迭代均值计算的另一套统计量。单侧正态近似的 p 值与经验置换 p 值含义不同。
7. 勾选环境相似性可获得 MESS（多变量环境相似性面）。负值表示至少一个连续变量超出参考范围。全域参考与按留出分区建立的参照不同，类别变量不参加计算。响应曲线可固定其余变量或逐样本替换后取均值。重叠度 D 与 I 仅在共同有效位置上比较非负预测。
8. 保存的模型可直接投影到另一组同名变量。归档包含 models/ENMxxx.json、曲线、可用的系数或原生重要性、rmm.json 和校验清单。纯结果包不保证包含原始资料。迁移包会包含获授权的输入文件，请按数据敏感度保管。

## biomod2 实用操作

- 在独立分析页可直接读取 CSV 做最优阈值、二元或丰度评分、按阈值二值化或过滤、样本分层、包络极值和两期变化统计。这些操作不需要训练完整集合。阈值转换和变化比较也可使用已对齐的 GeoTIFF。
- 标准训练可选择排除缺失环境记录。检查 excluded_environment.csv 中的原始行和数据集。原始表回投影时保留行号，缺失行的预测留空。训练掩码 TRUE 为训练，FALSE 为验证，NA 或空白从本折排除，仍可进入独立的全量拟合。
- GLM 公式筛选和双向逐步选择只读取实际训练行。AIC 的惩罚系数为 2。与锁定版本一致的 BIC 使用预测变量数的自然对数，BIC_n 使用该折训练样本数的自然对数。三者请分别报告。查看各折 glm_selection 内的候选、步骤和失败原因。
- 模型清单按算法、背景组、重复、折号或筛选指标查看。全量模型文件可能由同次训练的多个算法共享。可以只对指定单模型和变量输出响应曲线或置换诊断，不改变其余算法的拟合。
- 参考取分方式 biomod 先在整个模型目录决定用验证还是训练评分。auto 保持既有的逐成员选择。合并折外评价逐样本只使用未见过该行的成员。没有可用成员时该行不参与计算。共同训练、共同验证和合并折外评价分别保存。
- 预测栈可按有效成员求集合。正式加权预测只把有限、正权的可用成员重新归一，全部缺失时留空。参考输出按数据载体记录原包行为。权重衰减比值小于 1 会偏向排名较低的成员，极小值在参考舍入后可能无法归一。
- 二元范围变化、有序等级升降和连续数值变化分别标明统计依据。连续数值的 difference.tif 按两期全部有限值的合并极差缩放。仅在两期都有效的位置统计变化。没有有效基数时相关百分比留空。

### 对照计算和导出

- 使用 MAXENT 折内选择时，选择 maxnet 或 Java Maxent 作为候选评分器。外折训练子集内重分组和选参，再用选定特征类与正则化倍数调用 Maxent 3.4.4。需要完整版。不要同时启用通用网格调参、流行率加权、自动筛选和用户权重。每个外折候选不超过 16 个。只有声明的环境列参与拟合，坐标与折号不作特征。候选、分组、内折分数和赢家写入 maxent_tuning 目录。
- 可额外导出 scaled 目录。二元、存在和相对丰度可生成 0 到 1000 的副本，计数与丰度可选保留 0 至 9 位小数。只转换最终单模型与集合主值，原始预测、掩膜、分类和统计结果保持不变。不同于先把成员舍入再求集合的顺序，二者可能相差一个千分单位。
- 用户分组验证可另交带相应 fold 编号的独立发生表。启用前请核对测试记录和训练发生记录互不重叠，且每组均有留出样本。去重或缺失清理使一个用户分区消失时会停止本次计算。
- 全量模型的 AICc 权重和推荐名单使用不同的候选范围。权重以所有可计算全量 AICc 的设置为分母。分折不完整的候选不参与推荐，推荐子集的权重和可能小于 1。调查强度加权样本不能直接充当等权背景似然域。
- ENMeval 自动随机背景从有效环境域抽取。独立测试点不会改变抽样池。同一发生像元也可以被抽为背景。普通随机栅格在至多 1,600 万像元、至多 10 万行时按 terra 1.8-93 内存分支的纬度权重和随机数顺序重放。这个权重不等同于像元实际面积。大栅格使用等像元流式抽样，并在结果中提示。显式参考抽样、调查强度和距离等限制分别按所选方案处理。
- 当前场景是纯表格时，D/I 指标采用实际进入拟合的发生记录和背景点。结果与分开或合并文件的组织方式无关。不能把这类样本重叠度当作等面积地图重叠度。

## 可复查的输入示例

以下示例为 POST /api/runs 的 JSON。文件名是已挂载的服务器数据或成功上传后返回的逻辑路径。所有请求均须使用实例访问令牌。最小示例展示配置形式，真实建模需由研究者确认单位、分类水平、分组和有效样本量。

### 发生记录与背景点分表

~~~json
{
  "name": "四折候选评估",
  "kind": "enmeval",
  "project": {
    "observations": "data/occ.csv",
    "table_columns": ["bio1", "bio12"],
    "response": "binary",
    "weights": "uniform",
    "workers": 3,
    "seed": 42,
    "enmeval": {
      "taxon": "Abies alba",
      "background_file": "data/bg.csv",
      "algorithm": "maxnet",
      "partitions": "randomkfold",
      "kfolds": 4,
      "fc": ["L", "LQ", "LQH"],
      "rm": [1, 2],
      "do_clamp": true,
      "validation_bg": "full",
      "aicc_domain": "background",
      "rank_by": "aicc",
      "output": "cloglog",
      "mess": true,
      "overlap": true,
      "null_iterations": 10
    }
  }
}
~~~

训练表和背景表均应提供 bio1、bio12。若字段中提供了 species，其值要与 taxon 一致。空间分块和 Java 方法还需要经纬度。表格中的背景可与发生点同址。独立留出发生点不可与训练发生点重合。栅格模式改用 layers，变量名采用文件主名。棋盘按有效栅格的行列索引计算。界面只允许非空、合法、去重的候选组合。

| 参数 | 可选值或约定 |
| --- | --- |
| algorithm | maxnet、maxent.jar、bioclim |
| partitions | block、checkerboard1、checkerboard2、randomkfold、jackknife、user、testing、none。checkerboard 可根据尺度数选择基础或分层方案 |
| orientation | lat_lon、lon_lat、lat_lat、lon_lon |
| aggregation | 基础棋盘一个正整数，分层棋盘两个正整数 |
| validation_bg | full 或 partition。后者适用于有分区背景的空间设计 |
| abs_auc_diff | 默认 true。false 保留训练减验证 AUC 的符号 |
| do_clamp | 先限定连续变量的范围，再做预测。clamp_left 与 clamp_right 为变量名数组，未指定为全部，空数组为不限制该侧 |
| fc、rm | 按 LQHPT 排列，特征组合变化快于正则化倍数。rm 必须为正数 |
| output | cloglog、logistic、raw、exponential、link。link 是对数尺度，不能用于 D/I |
| bioclim_tails、tails_grid | 一个尾部方案或多个候选方案，按训练变量顺序。不可同时指定 |
| aicc_domain | auto、raster、background、none |
| rank_by | auto、aicc、auc_val、auc_diff、or_10p、or_mtp、cbi_val、auc_train |
| mess、mess_reference、mess_maps | 全域相似性、occurrences 或 background 参考、可选分区栅格 |
| curve_type、curve_expansion | 1 固定其余变量，2 逐条改变后求均值。默认横轴两端各扩展 0.025 的训练跨度 |
| null_iterations、null_candidate | 0 关闭，或 2 至 999 次重拟合。候选编号从 1 开始 |
| remove_duplicates、na_rm | 默认去除栅格同像元重复发生记录，排除缺失环境值。排除记录保留数据来源与行号 |

同一数据集可比的 AICc 计算采用 K 个非零参数和 n 条发生记录。原始强度的自然对数之和记为 LL，公式为 `2K − 2LL + 2K(K+1)/(n−K−1)`。仅使用有限的有效候选计算 ΔAICc 和归一化权重。原始密度的归一化假设是背景能代表研究区域。调查强度加权抽样改变了背景分布，需核对抽样目的和似然解释。遗漏率的 10% 截断使用 ENMeval 的观测顺序统计量，与通用百分位插值可能不同。留一法的方差校正按原包计算，CBI 没有足够独立样本时留空。

### 直接优化二元预测的阈值

~~~json
{
  "name": "复核观测与预测",
  "kind": "biomod",
  "project": {
    "observations": "data/validation.csv",
    "biomod": {
      "tool": "statistics",
      "observed": "presence",
      "predicted": "fit",
      "settings": {
        "operation": "bm_FindOptimStat",
        "metrics": ["TSS", "KAPPA", "AUCroc"],
        "nb_thresh": 100,
        "mpa_perc": 0.9
      }
    }
  }
}
~~~

独立评分用原始字段名。阈值优化、以给定阈值评分及直接变换是不同操作。数值型最优值与原始指标有时不同，查看 best_stat、raw_stat、cutoff、status。原包的灵敏度和特异度以百分数报告，其阈值相等时的处理可能与分类统计不同。使用 `POST /api/biomod/statistics` 可直接提交 obs/fit 数组或计数矩阵。文件任务不同时接收内联向量。

| tool | 主要字段 | 结果 |
| --- | --- | --- |
| statistics | settings.operation 为 bm_FindOptimStat、bm_CalculateStatBin、bm_CalculateStatAbun 或 bm_BinaryTransformation | statistics.csv、transformed.csv 或栅格 |
| sample | observed、ratio 和工程种子 seed | calibration.csv 中的训练与验证标记 |
| sre | observed、工程 table_columns、sre_quantile、可选 scenarios。省略 observed 时全部行视作发生记录 | sre_limits.csv，按变量取有效发生点的分位数，同时输出预测 |
| range | basis 为 binary、ordinal、numeric。表格传 current、future 列名数组，栅格用 layers 按基期、对照期排序 | range_summary.csv、逐行变化或配对 GeoTIFF |

### 重放已归档的 ENMeval 模型

~~~json
{
  "name": "模型二的未来投影",
  "kind": "project",
  "source": "替换为原评估任务编号",
  "project": {
    "layers": ["data/future/bio1.tif", "data/future/bio12.tif"],
    "projection_members": ["ENM002"]
  }
}
~~~

不需要再次提供训练表，预测变量按名称核对、恢复原始顺序。也可给单张包含各预测变量列的 CSV。评分和排序属于原评估任务，重投影不会生成新的验证分数。模型清单 API 可以按编号查单项状态、投影文件和 SHA-256。对来源完整的工程使用迁移包保留原始输入。

## 数据边界与支持范围

一次最多 64 个 ENMeval 候选、24 个预测变量、64 个投影情景。原始观测表每份最多 150,000 行。常规独立评分最多 250,000 行、10,000 个阈值。ENMeval 拟合任务有总规模上限，超过时按候选或情景分批。原生候选按可用处理器与内存预算限制最多 8 个工作线程。Java 拟合串行。零模型按一个连续随机数流顺序执行以保留给定种子的抽样次序。模型文件和输出大小另有限制。

| 参考工具 | 可直接完成的工作 | 保留差异或未实现的部分 |
| --- | --- | --- |
| [biomod2](https://biomodhub.github.io/biomod2/reference/index.html) | 数据格式化、抽样、分折、单模型、调参、集合、投影、诊断、变化和报告 | 任意 caret 控制对象、R 函数权重、gam::step.Gam 和全部 GAM 平滑族、任意输出驱动和 R 环境内的 S4 方法不全。显式校准策略混合全量与分折成员时可能保留原包会移除的全量成员 |
| [ENMeval](https://jamiemkass.github.io/ENMeval/reference/index.html) | 三种内置算法、分区、候选、遗漏率、AICc、CBI、零模型、重叠、MESS、曲线、权重解析和重放 | 不执行任意 user.enm 和 user.eval 回调，不读写 RDS 或转换旧版 S4 模型。用户分组可提供独立发生表，不执行自定义评估函数。密度线和图形排版为原生实现 |
| [Maxent](https://biodiversityinformatics.amnh.org/open_source/maxent/) / [maxnet](https://cran.r-project.org/package=maxnet) | LQHPT 特征组合、正则化、分类变量、原始密度等尺度与归档重放 | Java 训练需要完整版。任意 Java 命令参数、任意 R 公式和外部权重文件的执行不开放 |
| [blockCV](https://cran.r-project.org/package=blockCV) | 变程建议、空间网格、按组和缓冲验证 | 不含全部聚类分折、NNDM / kNNDM 距离匹配和任意空间多边形调整 |
| [SDMtune](https://consbiol-unibern.github.io/SDMtune/reference/index.html) | 折内变量筛选、参数搜索、候选表、排序和短名单 | 未重现全部遗传搜索、jackknife 变量删除策略和 SWD 对象转换 |
| [flexsdm](https://sjevelazco.github.io/flexsdm/reference/index.html) | 可达区、环境分箱、空间稀疏化和调查强度抽样 | 没有完整的小模型集合族、全部空间插值和事前事后分布约束 |
| [CAST](https://hannameyer.github.io/CAST/reference/index.html) | 适用范围、相异度和局部样本密度 | 缺少完整时空折设计、距离匹配与误差剖面。AOA 尚不能与逐折排除掩码叠加 |
| [Wallace](https://wallaceecomod.github.io/wallace/reference/index.html) | 绘图、编辑边界、阶段记录及导出、模型和迁移结果检查 | 未提供它的插件系统、在线记录库与全部气候数据下载器、完整的 PCA 生态位分析 |

本地封存的输入与模型以只读方式复核。工作台使用自己的工程、模型和校验格式。不同来源下的报告布局、脚本语言和输出对象类不保证互换。每项上游名称的对应关系见 [接口索引](../validation/v029/interfaces.csv)，实际通过情况见 [验证记录](../validation/v029/README.md)。
