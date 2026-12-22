# Sdmflow

Windows x64 独立物种分布建模工作台，当前为 0.2.0 便携预览版。直接运行 Sdmflow.exe 即可。开发计划见 [docs/development-plan.md](docs/development-plan.md)。

## 当前可用

- 桌面选择单物种出现点 CSV 和 1 至 24 个同网格环境层。
- 纯 Rust 读取 GeoTIFF，按条带或瓦片获取共同有效像元。执行类别平衡的岭惩罚逻辑回归、五折验证及按行投影。
- 输出相对适生性 GeoTIFF、逐样本折外分数与含来源摘要的 JSON 模型，无需安装额外语言环境。

当前不包含完整 biomod2 功能。旧版 README 和 TODO 已归为历史记录。旧版本模拟输出不得用于科研分析。请勿使用旧版 install.bat，该脚本针对开发用 CLI 并会修改用户 PATH。

## 开发

Windows 下执行 `cargo test --workspace --locked` 和 `cargo build --release --locked -p sdmflow-desktop`。桌面版只链接 sdmflow-engine 和桌面版自身的依赖。sdmflow-cli 为旧版迁移和回归验证保留。旧版插件的 Python 测试单独执行。Windows 安装器使用 packaging/compile-installer.ps1 和 NSIS 构建。离线参考数据生成脚本见 [验证说明](validation/README.md)。

[桌面版使用说明](docs/desktop.md)
