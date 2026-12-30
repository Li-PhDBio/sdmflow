# Sdmflow 0.26.0 复测入口

验证脚本只在隔离 QA 容器中使用。它们不进入运行镜像，参考工具和 R 不参与生产任务。下列路径反映验收时的目录结构。换服务器后先在独立工作卷复现目录并修改测试地址，切勿把生产工作卷或令牌用于测试。

## 三组互补的验证

- Rust 在新源码副本运行 cargo test --offline --locked --workspace --no-fail-fast -- --test-threads=2。最终 460 通过、0 跳过。服务器构建采用严格 Clippy，另将三个包的 Clippy 诊断和本轮改动行核对，未留新增告警。
- 在 QA 容器内把 spec 置于 /work/spec。服务使用仅测试可达的回环地址，凭证保存在私有文件中。v026 下包含基于 Chromium、标准库 HTTP 和数值复算的脚本。先按 v026/driver.py 设置 QA_TAG 与 QA_PORT。最终支持的运行顺序、参数、图像编号及每组结果见验证归档 a263-suite/manifest.json 与 advanced.json。不得沿用历史测试凭证。
- 外部参考表、原始 R 函数和公开输入单独保留。本目录只带复测代码及公开来源摘要。先按上一级 README.md 核对公开的 biomod2 栅格与折对照，不能把新结果复制为参照答案。固定包和源文件的来源、版本及哈希在验证归档 methods 目录中。

## 数值基准

spec/next/run_original.py 将原始比较分为正式与参考两次运行。第一个 R 程序非零退出代表 18 项正式不一致，本次不会忽略它或改变容差。decompose.py 独立重建逐像元阈值及权重变化。check_release.py 在原始流程以外通过实际服务接口上传、训练、下载归档，再运行同一组 R 判据。该脚本记录了本次基准下 172 与 190 两个预期计数，未来若评估新算法，应先检查完整比较表再解释数量变化。

spec/next/multispecies.R 从公开 DataSpecies 生成五折任务，按物种和种子冻结输入。GLM 使用 stats，SRE 直接使用已核验的 bm_SRE 函数及其内部辅助函数，RF 使用 randomForest 4.7-1.2 的 500 棵树设置。run_six.py 与 compare_six.py 比较折外和全量结果。需 R、terra、jsonlite、randomForest 以及 Python 的 numpy 和 rasterio。参照文件会拒绝覆盖同名运行，请给每次复测使用唯一标签。

spec/all14/replay.py 通过 --port、--token-file 和 --tag 指定隔离候选、仅含测试凭证的私有文件及新的输出标签。它使用已有的六物种分折和 defaults.json、input.json 的校验值。compare_release.py 在同一 QA 工作卷中按行与既有全算法基线比较。全算法复跑不代表所有算法与 R 实现等价。发布验证归档提供汇总和折外数值，完整原始运行树由 QA 单独保存。

spec/choice026 存放 MAXNET 和 AOA 合成试验、对照代码与收敛敏感性脚本。choice-boundaries.py 在复本上分别按 inclusive 和 strict 重算。固定 CLI 标签 026a 用于探索，026b 与最终 RC3 的建模 CLI 哈希一致，供正式核验。与生产镜像的网页服务二进制文件不能混用。

REA 方法脚本以开发容器内的已校验公开源树为输入。文件清单和字节位置不能代替动态数值试验。Java Maxent 3.4.4 只做归档、类标识与进程结果核对，没有从类名推断完整求解器。验证脚本中绝对路径和测试回环端口仅为原始试验上下文。
