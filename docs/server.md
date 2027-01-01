# Sdmflow 服务器开发与恢复

当前开发和部署版本为 0.29.0，源自 0.24.0 的 Rust 工作流。Linux 服务、浏览器资源、测试输入和实际研究数据分开存放。开发、验收、部署使用不同的 Docker 容器。禁止将服务器主目录、Docker 套接字、用户密钥或真实研究工作卷挂载到开发环境。

## 代码位置与调用关系

- crates/sdmflow-engine 是原生计算库。包含模型拟合、数值评价、集合规则、模型适用范围与变量统计。
- crates/sdmflow-desktop 的库目标保留既有工程格式和训练、采样、投影、重组、迁移逻辑。crate 名沿用历史名称，Linux 服务只链接库，未加载 Win32 程序。src/main.rs 仍是历史 Windows 入口。
- crates/sdmflow-server 是 Linux HTTP 程序。inputs 处理分批上传、路径和预览，storage 解析逻辑数据目录，jobs 持有有界队列和工作区锁，results 汇总研究结果，maps 负责地图与分区，downloads 负责流式下载和可迁移包。
- web 是纯浏览器前端，由构建脚本嵌入 Rust 可执行文件。运行时不需要公网资源、npm 或本地桌面程序。数据表、集合设置、图表、地图和文件选择分别实现。
- packaging/linux 包含离线部署入口与镜像构建辅助程序。历史 Windows 文件及 R 参照脚本保留用于复核，不属于 Linux 生产运行时。

## 当前开发和测试容器

开发容器内的源码位于 /work/src。Rust 工具链和缓存位于 /opt/sdmflow-development。进入容器后使用下面的环境。每次行为修改先提交一个可复核的小例子到测试容器，观察失败后再实现。开发容器只编译和静态检查，正式测试在另一容器中执行。

~~~sh
export PATH=/opt/sdmflow-development/rust/bin:$PATH
export CARGO_HOME=/opt/sdmflow-development/cargo
export CARGO_TARGET_DIR=/opt/sdmflow-development/target
cd /work/src
cargo clippy --offline --locked -p sdmflow-server --no-deps --all-targets -- -D warnings
cargo build --release --offline --locked --target x86_64-unknown-linux-musl -p sdmflow-server
sh packaging/linux/context.sh /opt/sdmflow-development/build-new "$CARGO_TARGET_DIR/x86_64-unknown-linux-musl/release/sdmflow-server"
~~~

编译使用 Rust 1.100.1、Linux x86-64 和 musl 标准库。context.sh 生成只包含生产文件的运行镜像上下文。基础镜像为 scratch 时提供 13 种原生算法。需要 Java MAXENT 时使用已核验的 Java 17 和 Maxent 3.4.4 基础镜像作为 BASE。该镜像在 Ubuntu 22.04 上包含无头 OpenJDK 17 和 0.24.0 随包 Maxent 3.4.4。其组件清单与标注见 packaging/linux/java.Dockerfile 及运行镜像内 /opt/sdmflow/Maxent。公共 Java 组件校验值保存在 Rust 适配器中。不要将任意用户上传的 JAR 当作模型后端执行。

测试容器持有自己的 /opt/sdmflow-testing/rust 与 /opt/sdmflow-testing/cargo。在独立的源码副本内运行下列命令。QA 需要有 Python 3、Java 11 以上和 C 链接工具，用于旧 CLI 环境探测和编译测试，均在 QA 容器中提供。

~~~sh
export PATH=/opt/sdmflow-testing/rust/bin:$PATH
export CARGO_HOME=/opt/sdmflow-testing/cargo
export CARGO_TARGET_DIR=/opt/sdmflow-testing/target
export CARGO_PROFILE_TEST_DEBUG=0
cargo test --offline --locked --workspace --no-fail-fast -- --test-threads=3
~~~

同一候选镜像另起验证实例，与 QA 共享测试网络，使用单独工作卷。使用 QA 凭证请求测试服务。禁止把正式工作卷或令牌交给 QA。浏览器与数值复核脚本留在 QA 的 /work/spec。当前源码归档的 validation/server 也收录复测脚本，不含任何令牌。脚本约定端口和 QA 凭证文件只适用于隔离测试区。

## 访问约定

浏览器通过同源 HTTP 请求访问。除静态页面和健康检查，接口要求 Authorization 请求头中的 Bearer 凭证。输入采用逻辑路径 data、uploads、examples、derived。所有结果路径相对于已完成的运行。服务不接收任意系统路径、shell 命令或外部服务地址。

| 请求 | 作用 |
|---|---|
| GET /api/health | 版本和存活状态 |
| GET /api/connection | 实际服务端口、受管部署对应的外部端口、活动任务数 |
| POST /api/connection/plan | 校验两个目标端口，返回管理员可使用的部署命令，未执行 |
| POST /api/biomod/statistics | 直接计算向量或混淆矩阵的评分与阈值 |
| POST /api/enmeval/lambdas | 解析 Maxent 权重文本并返回变量、系数、特征类型及常量 |
| GET /api/runs/{id}/models | 已归档的单模型、集合、ENMeval 候选与筛选条件 |
| GET /api/bootstrap | 可用算法、响应、指标、默认工程与上传限制 |
| GET /api/files、/api/preview、/api/raster | 查询授权目录、CSV 分页及 GeoTIFF 元数据 |
| PUT /api/upload | batch 为本次上传组，name 为文件名，体为原始字节，同名拒绝覆盖 |
| POST /api/example | 打开内置欧洲冷杉示例 |
| POST、GET /api/projects | 保存不可变配置版本或显示工程列表 |
| GET /api/projects/{id} | 读取具体版本 |
| POST、GET /api/runs | 以 name、kind、project 及需要时的 source 创建任务或读取历史 |
| GET /api/runs/{id} | 获取状态、错误码和当前进度 |
| POST /api/runs/{id}/cancel | 请求协作取消，等待内核停止 |
| GET /api/runs/{id}/config、/summary | 打开运行快照与结果摘要 |
| GET /api/runs/{id}/map | 按 layer、width、height、zoom、x、y 读取帧，同时给出 px、py 时读取该像元 |
| GET /api/runs/{id}/regions | 按图层序号与 zones 指定的整数区划返回区域统计 |
| GET /api/runs/{id}/table、/file | 查看 CSV 分页或下载单个产物 |
| GET /api/runs/{id}/archive、/portable | 下载结果包或含原始输入的迁移包 |

任务类型 prepare、validate、train、project、assemble、enmeval、biomod 分别表示核查、仅分折验证、正式拟合、归档重投影、重组、ENMeval 评估、biomod2 独立分析。每项任务有独立标识和不可变配置。仅做分折验证的根目录不包含全量模型，不能被误当作基础集合。已受理与计算成功要分别处理。重新提交相同计算配置时由引擎验证检查点。

## 研究口径

训练样本和外部评估样本分开。分组、网格支持按独立单元进行内层调参。多参数选择依据汇合后的内折留出预测，不能用内折分数直接算术平均代替。多参数选择值见 metrics.json 的 tuning[].chosen，不使用旧的单一参数列替代。

分区汇总使用共同有效区域和球面像元面积，区号 0 有效。质心位移使用地心单位向量进行面积加权后计算大圆距离。参考投票和参考权重图层始终与正式图层分开。旧版兼容性与参考数值偏差见 docs/compatibility.md。

设计参考 [Apple DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/990a5dcc995de6690a4af28ad65c2cad0b2eb475/design-md/apple/DESIGN.md) 和 [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/layout)。算法对照来自 [biomod2](https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6)、[ENMeval](https://jamiemkass.github.io/ENMeval/reference/ENMevaluate.html)、[blockCV](https://github.com/rvalavi/blockCV)、[SDMtune](https://consbiol-unibern.github.io/SDMtune/reference/index.html)、[CAST](https://hannameyer.github.io/CAST/reference/aoa.html) 等。算法族名称一致不代表参数、随机过程或估计值完全等价。
## 准备发布镜像

在项目专用的开发容器中执行编译。脚本使用 /opt/sdmflow-development 下已有的 Rust 工具链、musl 构建目标和与 Cargo.lock 匹配的依赖缓存。编译目录名应当唯一。以下命令假定服务器上的开发容器叫作 sdmflow-dev，源码位于 /work/src。

~~~sh
docker exec -w /work/src sdmflow-dev sh packaging/linux/compile.sh my-build
docker exec sdmflow-dev tar -C /opt/sdmflow-development/build-my-build -cf - Dockerfile rootfs | docker build -t sdmflow-candidate:my-build -
~~~

以上使用 scratch 基础镜像。若需要 Java MAXENT，请先核对 Maxent 3.4.4 的校验值与许可，准备 packaging/linux/java.Dockerfile 所需的 Maxent 目录和 Java 17 基础层，再通过 docker build 的 --build-arg BASE 指定该镜像。验证用实例需独立的端口和工作卷。直接部署现成版本请阅读 [离线包说明](../packaging/linux/README.md)。

## 数据验证脚本

validation/server/independent/suite7.py 汇总黑盒验收。validation/server/biomod.py 使用已在 QA 目录 /work/public-reference/biomod2 下冻结的公开 GuloGulo 参照数据。可按 validation/README.md 在独立参照环境重建，勿将 R 连接到生产服务。validation/server/app.py、science.py、budget.py、review.py 分别验证响应覆盖、空间与模型能力、收敛与自适应重启、按折诊断与分区。

## 0.26 可重放的研究设置

项目中的所有路径均使用逻辑路径。新增 derived 挂载只接受服务生成的工作区内产品。以下片段用于说明字段，分别合并到满足对应条件的现有项目。启用调查强度抽样后不能同时宣称等权训练背景为 AICc 的归一化域。

~~~json
{
  "screen":{"max_correlation":0.85,"max_vif":5,"protect":["bio12"]},
  "env_filter":[{"variable":"bio12","width":50,"origin":0}],
  "aoa":true,
  "aoa_options":{"density":true,"lpd_boundary":"strict","pair_sample":200000,"encode_factors":true}
}
~~~

| 接口 | 请求和输出 |
|---|---|
| POST /api/landscape | project、width、height。返回含坐标范围、显示变量和发生点的 PNG 预览。每边最多 4096，合计不超过 200 万像素。 |
| POST /api/spatial-range | project 和 options。source 可取 environment、response、residual。残差需指定 column。可设 variables、sample_size、bins、max_lag_km。未拟合出变程时 suggested_block_km 为空。 |
| POST /api/areas | project 和 options。method 为 mcp、buffer、bmcp、bbox 或 polygon。按方法提供 buffer_km、bounds 或 geojson。group_by 和 groups 用于按列挑选。返回 files 节点下的逻辑路径。 |
| GET /api/derived/file | path 严格限定在 derived/批次目录下的 area.tif、accepted.csv、excluded.csv、area.geojson 或 provenance.json。无矢量输出时 geometry 为空。 |

内折搜索举例。先在项目启用 MAXNET 并选择二元或出现点响应。只有确实代表研究背景的等权训练背景才适合下例。选择依据不读取外折和独立评估的响应。AICc 使用非零系数个数 k 和发生记录数 n，要求 n 大于 k 加 1。order 按列出的先后次序排序，不对不同量纲的指标求和。

~~~json
{
  "tune":true,
  "parameters":{"maxnet_iterations":5000,"maxnet_restart":true},
  "search":{"MAXNET":{
    "axes":{"maxnet_features":["L","LQ"],"maxnet_penalty":[1.0,2.0]},
    "folds":3,"budget":4,
    "selection":{"order":["or10","auc","ncoef","aicc"],"max_or10":0.2,
      "aicc_domain":"training_background","require_convergence":true,"retain_candidates":false}
  }}
}
~~~

另一个使用调查强度的配置为 `{"response":"presence","pseudo_absence":"random","bias_layer":"data/effort.tif","reference_sampling":false}`。还需有效环境图层与出现点，禁用聚合和优先级掩膜。抽样使用加权无放回方法，种子由 pa_seed 或 seed 提供。个体抽样权重和模型训练权重分别记录。

多气候模式方差分解只用于本次重新训练并投影的单模型。要先在 scenarios 中注册相同网格、相同变量的栅格组合，并在 models 中启用目标单模型。以下名称均由项目提供，不能自动证明时间和路径相符。

~~~json
{
  "climate_groups":[
    {"name":"mid","period":"2041-2060","pathway":"ssp245",
     "scenarios":{"GCM_A":"scenario_A","GCM_B":"scenario_B"},"models":["GLM","SRE"]}
  ]
}
~~~

该分析对每个有效格点用总体方差，按平衡交叉表的边际均值和残差求三个分量。每个组合只有一个值，没有可独立估计的随机误差项，不做 F 检验。各气候模式与单模型等权。逐像元的总方差、分量、份额和零方差掩膜由各组目录保存，组汇总附闭合误差。不得据此推断真实扩散或因果效应。

旧版需要 Java 时继续使用已核验的同一 JRE 基础层。发行镜像只放编译产物、必要的运行时和许可文件。验证脚本与外部对照记录不随软件服务加载。

版本验收的原始口径和复测入口见 [0.26 数值与服务复测说明](../validation/v026/README.md)。

## 0.27 新建与旧工程兼容

新浏览器会话的 /api/bootstrap 和 /api/example 明确传出 maxnet_iterations=5000、maxnet_restart=true。项目库与历史配置仍使用旧的隐式值 600 和 false，防止旧 JSON 中有意省略的默认字段在升级时变义。API 客户端新建时应使用 bootstrap 中的默认对象。完整配置导入、命令行读取和旧项目重开均以保存的设置为准。

本轮对照使用的模型参数片段如下。每组训练还需指定响应、层、发生记录、用户分折和种子。直接把某一个参考选项单独启用，不能复现整组配置。

~~~json
{
  "response":"binary","cv":"user","weights":"uniform","folds":5,
  "reference_options":true,"bigboss_options":false,"tune":false,
  "dnn_recipe":"cito_matched",
  "parameters":{
    "ann_optimizer":"nnet","ann_units":6,"decay":0.05,"epochs":300,
    "maxnet_solver":"glmnet","maxnet_features":"auto","maxnet_penalty":1.0,
    "maxnet_iterations":5000,"maxnet_restart":true,
    "maxent_penalty":1.0,"maxent_iterations":500
  }
}
~~~

在 glmnet 模式中，maxnet_iterations 和 maxnet_restart 保留为切回原生求解器时使用的草稿参数。它们不控制 glmnet 路径。输出中的 solver、criterion、path_levels、limit、iterations 和 adaptive_restart 表明实际生效的求解器与判据。验证时用二项偏差相对步长与路径预算检查，不能混用原生求解器的系数变化停止判据。nnet 使用独立的全批优化和收敛诊断。旧配置仍使用 ANN 的 Adam 和原生 MAXNET。

数值复测使用独立 QA 容器。来源索引和算法证据保留到文件字节位置，见 [0.27 复测说明](../validation/v027/README.md)。用户界面不读取测试数据，不暴露容器的 R 会话，发布包不包含测试凭证。

## 0.28 工作流接口

所有新增接口沿用实例授权及只读结果目录。保存工程时，同级可选 editor 对象保存边界草稿、历史运行关联和候选短名单，最大 1 MiB。提交计算时只有 project 进入建模配置。旧项目省略 editor。服务端从密封归档读取候选，不接受客户端上送的模型文件。

| 路由 | 说明 |
|---|---|
| GET /api/runs/{id}/candidates | 核验结果清单和指标文件，按算法及外折返回候选、参数、原赢家、可用状态、得分及存在的详细指标。RUN0 表示全量，其他编号对应外折。 |
| GET /api/runs/{id}/stages | 仅列出已有文件的阶段及原始字节数。 |
| GET /api/runs/{id}/stages/{stage} | 按服务端阶段白名单生成 ZIP，复制期间核对原结果摘要。 |
| GET /api/derived/archive?path=derived/批次/area.tif | 校验并打包可达区结果，禁止其他文件或工作区路径。 |

以下为表格模式的参数片段。栅格模式使用 bins 时去掉 range，由有效研究区决定范围。混合分箱时不同轴可使用不同规则。

~~~json
{
  "screen":{"method":"spearman","max_correlation":0.85,"max_vif":5,"protect":["a"]},
  "env_filter":[{"variable":"a","bins":40,"range":[1,47]}],
  "env_keep":"seeded","env_seed":71,
  "cv":"user","folds":3,"cv_buffer_km":0.25
}
~~~

按折缓冲先在外折训练候选中排除邻近行，再进行变量选择与内层调参。各折训练输入与评价随之变化，不将已排除行当作缺失类别。全量拟合的训练集仍为所有有效行。折数上限 30，训练角色总量最多 2,000 万。AOA 对逐折排除尚无对应口径。本版拒绝该组合。

详见 [0.28 验证说明](../validation/v028/README.md)。

## 0.29 建模与评估接口

项目结构和输入示例见 [0.29 方法与适用范围](methods-0.29.md)，部署和端口迁移见 [Linux 手册](../packaging/linux/README.md)。

- `GET /api/runs/{id}/models` 只读取已完成 train、assemble 和 enmeval 任务的封存清单。过滤字段为 id、kind（single/ensemble/enmeval）、pa、cv、fold、algo、filtered_by，offset 从 0 起，limit 默认为 50，范围 1 到 200。给定 id 时可查看 detail。position 是共享文件中从 0 起的索引，fold=0 表示全量拟合。模型名、运行号、相对文件名、哈希是不同字段。先检查下载文件摘要，再按 position 选取共享文件中的目标。
- `POST /api/biomod/statistics` 使用独立工具的 settings 对象。数据可为 obs/fit 数组，数组中的 null 对应缺失。混淆矩阵可传 `{"operation":"bm_CalculateStatBin","metrics":["TSS"],"contingency":{"tp":5,"tn":7,"fp":1,"fn":2}}`。此接口即时计算，不持久化。已保存的 CSV 与大表请用任务队列。即时请求仍受 2 MiB 请求体上限限制。即时评分和系数解析共享三个专用名额，读取 JSON 最长 15 秒，名额占满返回 429，读取超时返回 408，文件上传不受此计时限制。
- `POST /api/enmeval/lambdas` 只接受 `{"text":"…"}`，不接收文件路径，不解释代码。页面限制 1 MiB。导出的 Java 模型含原始权重和解析表，变量名与训练变量顺序的对应关系见该候选的 JSON。该接口用于审查模型。
- `POST /api/connection/plan` 接收 `{"host_port":19090,"listen_port":8123}`。运行中、未受管或端口不变返回冲突。此接口不操作宿主机。仅安装器可调用容器内 port-pause 和 port-resume。正在写入、排队或运行时拒绝暂停，迁移候选在健康检查成功后由安装器调用 port-resume 才恢复写入。中断时保持只读，不会在控制终端长时间卡住时超时放行。
- HTTP 服务监听端口依次读取命令行 `--port N`、环境变量 SDMFLOW_PORT 和 SDMFLOW_BIND 的端口部分。使用当前记录的监听地址执行 health，不假定服务仍监听 8080。安装器给受管容器写入 SDMFLOW_INSTANCE、SDMFLOW_HOST_PORT 和 SDMFLOW_HOST_BIND。手动部署不能通过未声明的映射推断宿主端口。
- 独立工作卷使用实例令牌。集成测试用单独的 Docker 网络和数据卷，服务本身不需要访问 Docker API。阅读 [Docker 端口发布文档](https://docs.docker.com/engine/network/port-publishing/) 了解回环发布、直接路由与旧版 Docker 的边界。
