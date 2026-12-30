# Sdmflow 0.27.0 数值复核

使用与生产隔离的 Docker 工作卷。只有 R 对照和验收脚本需 R 与 Python，服务镜像没有这些依赖。不得映射生产数据卷、密钥或 Docker 套接字。保留原始输入，所有重复实验使用新目录。下文的绝对路径都属于本次服务器容器，其他环境可按目录结构映射。

## 快速复核

完整验证归档的 paired 子目录提供 verify_paired.py、paired_predictions.csv.gz、by_case.csv、by_species.csv。使用 Python 3 标准库在隔离 QA 容器执行 python3 -B verify_paired.py 可以重新计算所有折外预测的 AUC、Brier、Pearson、分类翻转和筛查判定。

## 从头运行的顺序

1. 按 validation/v026 准备六物种公开点位、用户五折和 WorldClim 五层栅格。核对输入和来源 SHA-256。固定环境变量顺序 bio3、bio4、bio7、bio11、bio12，三组随机种子 42、314、2718。测试容器中原始数据位于 /work/public-reference/biomod2，分折位于 /work/spec/next/public6_r2。
2. 在 /work/spec/027 中先运行 create_matrix.py，再运行 exact_inputs.py。使用 matrix_raw 表，把 TIFF 还原为足够精度的小数，避免在恰好等于树分裂阈值时因为写表舍入走错分支。每个物种验证 2,488 行的原始行号、像元号、分折和响应。既有 0.26 发布镜像的 all_oof.csv.gz 用作旧版本基线。
3. 独立 R 包参考计算分为 tree、splines、net 和 entropy 四部分。验证归档 methods/ 下有来源版本、REA 调用与方法证据，tree/profiles.csv 有每个树模型的模型参数与种子。各组脚本使用各自工作目录。R 包及其中间编译缓存不得进入生产镜像。
4. 仅使用对照样本对应的训练折拟合模型及标准化，不使用留出行选择模型或设置。比较未取整的二元概率。DNN 以同一 cito/torch CPU 环境重跑，记录初始参数与批次顺序。Java MAXENT 对照必须指定与应用相同的 Java 3.4.4 组件，另行记录 dismo 包内 3.4.3 控制。Sdmflow 的 Java 预测和 R 的 dismo 使用同一训练引擎，不能将此结果理解为两套独立求解器的验证。
5. 服务端从 API 真实上传、训练、下载。service/replay.py 接收 --port、--token-file 和唯一 --tag。BENCH_PROFILE=native 核查 14 个算法，BENCH_PROFILE=r 核查 11 个本轮对照算法。在独立容器使用 QA 密钥文件，绝不能把实际密钥传作命令参数。service/reaudit.py 按 tag 重新读取归档并进行独立排序及 Brier 核查。固定配置的新默认必须来自 bootstrap，不能将历史项目缺省解释为 5,000 次。
6. 在 QA 根目录运行 comparison.py final native1 r1，随后执行 review.py final native1 r1、controls.py。汇总前必须确认 r_oof.csv 已包含全部折。程序会拒绝重复行、错位、缺失或非有限预测。独立 R 复算使用双精度二进制交换，避免第二次十进制舍入改变并列值。preview 仅为运行监控，不进入最终筛查。
7. 对每个物种与算法，三种子平均绝对 AUC 差不大于 0.03 且每个种子的 Pearson 均不低于 0.90。MAXENT 另要求逐点绝对差不大于 0.00002。该指标和逐点相等是两个层次。报告另列 1e-6 超差计数和同一 0.5 分界线的分类翻转。
8. 原包警告、不同默认设置、旧版、干预副本和正式参照分别存放。mda 副本用于定位 FDA 差异，不用于正式筛查。针对未收敛、极端或重复情形，保留失败记录，不以降低验收条件处理。QA 运行脚本中有部分固定原始路径和版本号，完整重现时先阅读各组说明和工作目录约定。

## 代码与文档

Rust 源码在 crates/，浏览器资源在 web/，部署脚本在 packaging/linux/。R 参考材料仅用于核对。源包中的测试默认依赖 Linux x86-64、Rust、Python 和 Java 环境，在单独 QA 容器执行 cargo test --offline --locked --workspace --no-fail-fast。离线编译还需提前准备与 Cargo.lock 匹配的依赖缓存。
