# ODMAP 报告字段

ODMAP 由 Overview、Data、Model、Assessment 和 Prediction 五部分组成。方法依据为 Zurell et al. (2020), [A standard protocol for reporting species distribution models](https://doi.org/10.1111/ecog.04960), Ecography 43, 1261–1277。

odmap-1.csv 保留 [biomod2 团队发布的 ODMAP 空表](https://biomodhub.github.io/biomod2/reference/ODMAP.html) 的 84 行字段标识和顺序，以便结果交换和校验。参照版本为 [biomod2 4.3-4-9](https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6)。字段编号从 1 开始。第一行列名不计入编号。

Sdmflow 独立实现中文字段编辑、运行信息提取、结果表写入和 HTML 展示。用户可填 41 个字段，其余字段由程序按适用条件生成。没有来源的值保留为空。软件运行无需 R。
