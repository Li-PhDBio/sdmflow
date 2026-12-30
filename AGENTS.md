# AGENTS.md

## Project Rules

- Communicate in Chinese unless a task requires English output.
- Keep code comments in English.
- Do not introduce an R runtime dependency.
- Treat source datasets as read-only.
- Use tests first for behavior changes.
- Keep Rust core, Python workers, Java MAXENT integration, and QGIS adapters
  behind explicit interfaces.
- Do not revert edits made by other agents.
- Prefer stable machine-readable error codes and structured diagnostic payloads.

## Sdmflow 专项分工

- 主智能体负责确认需求、实现、合并、验证和交付。各角色共享工作树，分配互不重叠的文件范围，保留用户已有改动。
- 对涉及功能变更、缺陷修复或版本验收的 Sdmflow 任务，主智能体应调用 `sdmflow_qa` 独立审查和实测。提供候选程序、测试边界、独立输出目录和版本说明。主智能体核实发现，先补回归用例再修改，完成后交回测试员复测。
- 对界面、交互、地图呈现、报告布局或视觉验收任务，主智能体应调用 `sdmflow_design`。默认由设计师维护 `design/desktop/`，主智能体负责实际应用集成，界面改动同时交由测试员验证。设计师参考 Apple Human Interface Guidelines，保留 Windows 操作习惯。
- 专项智能体本身不得再委派。两名角色均不自行推送、发布或修改模型验收标准。角色文件位于 `.codex/agents/`。若当前客户端仅能使用通用角色，主智能体读取对应文件并按其中的要求委派。
- 每轮在项目验证目录保留缺陷记录和设计验收结果。将结论区分为已复现、已修复并复测、待复测或未覆盖。不能把原型截图或总测试数当作实际功能已通过的证据。

## Linux 服务开发

- 当前主线是 Linux 服务器的浏览器应用。开发仅在远程开发容器内，实际验收仅在独立 QA 容器，部署为独立运行容器。不得在用户电脑或服务器宿主机运行构建、测试或安装依赖。
- 生产工作卷与数据目录不得用作开发或 QA。浏览器界面由一个设计角色维护。先确认数据格式和目标口径再增加算法。
- 维护说明位于 docs/server.md。注意区分原始观测、背景点与伪缺失点，以及验证分数、筛选依据、投票与制图阈值。
