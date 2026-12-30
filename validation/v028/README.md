# Sdmflow 0.28.0 工作流复测

实际运行只需要 Docker。生产服务不需要 R、Python 或 Node。复测脚本只针对独立 QA 容器，不能指向生产服务或工作卷。

## 联合实验

把 integration 放在独立容器的 /work/spec/028/integration 中，提供专用候选服务与测试令牌文件。exercise.py 接收 QA 服务标签、回环端口及从未使用的新输出目录名。正式试验使用 028-integrated2、8415 和 trial2，脚本仅连接 127.0.0.1，令牌取自 /work/qa-<服务标签>.token。重复执行请替换输出名，避免覆盖原有结果。

该实验逐个提交核查、仅验证、训练任务。用同一输入检查环境分箱和源行标识，核对 ZIP 内的所有文件与完整归档的逐字节摘要，比较不同阶段的候选优选结果。真实地理编辑、调查强度图和栅格缓冲另有独立浏览器及专门测试。

## 无需服务的复算

验证归档内保留 integration/trial2 输入、导出表和实际候选预测。进入解压后的 integration 目录运行 Rscript --vanilla independent.R trial2，即可只用基础 R 重建每折球面距离和角色、Spearman 相关、训练与验证遗漏率、AUC、AICc、差值、AICc 权重及赢家。脚本将复算结果写入传入的目录，复核存档本身时请先复制试验目录。

REA 使用冻结的公开源树，依据 ENMeval、blockCV、SDMtune、flexsdm 和 Wallace 方法。代码位置、字节摘要与源包信息见验证包 methods。此处执行的是独立公式对照，未以脚本调用完整 R 包工作流。样例由确定性规则生成，不宜作为真实物种推断。

其余测试可在本目录的 scripts 和工程的 Rust 测试目录查找。候选环境的固定路径只用于该次验证。浏览器测试使用独立 QA 的 Chromium 和 Playwright，保持运行时密钥与交付材料分离。