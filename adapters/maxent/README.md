# Maxent 离线组件

该组件通过独立进程运行官方 Maxent，向训练任务传递两个 SWD 表。Rust 读取并验证 lambdas 参数，进行分块预测。LocalPreferences 为该 Java 进程提供内存偏好设置，避免向 Windows 注册表写入偏好。宿主程序不执行工程文件指定的 Java 路径。

## 构建输入

用单独的构建缓存准备以下文件。它们不提交到 Git 仓库。安装组件的脚本在复制前校验固定版本的文件摘要。更改版本时必须重新进行后端验证。

- 从 [Maxent 固定提交](https://github.com/mrmaxent/Maxent/tree/963d0114e05a39f92f832dfbe800c22442d9d8a6) 取得 ArchivedReleases/3.4.4/maxent.jar、LICENSE.md、license-summary.txt、license-3rd-party.txt。保持 JAR 原样。
- 从 [Temurin 21.0.13.1+2](https://github.com/adoptium/temurin21-binaries/releases/tag/jdk-21.0.13.1%2B2) 取得 Windows x64 HotSpot JRE ZIP，保存为 jre21.zip。保留发行包中的 legal、NOTICE 和 release。
- 使用 Eclipse ECJ 3.26.0，选项 `-proc:none -encoding utf8 -11`，编译 LocalPreferences.java。将生成的两个 class 文件放进上述缓存。
- 把缓存路径作为 packaging/stage.py 的第二个位置参数可生成包含该组件的软件包。不提供该参数时只生成纯 Rust 版。

完整安装包不要求用户另装 Java。后续向第三方分发之前需要再次核查适用的第三方许可证、来源及源代码提供义务。
