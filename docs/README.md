# Skill BOM CLI：使用与实现

这本书从一个可复现的项目安装开始，逐步说明声明、锁定、部署、审计以及开发本工具的方式。每一章都是普通 Markdown，可以直接在 GitHub 阅读，也可以访问 [在线文档](https://coolplayagent.github.io/skill-bom-cli/)。完整章节见 [目录](https://github.com/coolplayagent/skill-bom-cli/blob/main/docs/SUMMARY.md)。规范性需求仍以 [CodeSpec](https://github.com/coolplayagent/skill-bom-cli/blob/main/codespec/requirements/skill-bom-cli.md) 为准。

1. [能力介绍](00-capability/README.md)介绍项目与单个 Skill 的依赖声明、锁定、安装及审计能力。
2. [入门](01-getting-started/README.md)：安装 CLI，创建首个声明，认识 CLI Skill 发布包。
3. [使用指南](02-user-guide/README.md)：配置来源、解析版本、安装与离线运行。
4. [参考手册](03-reference/README.md)：命令、文件格式、BOM 与错误处理。
5. [贡献者指南](04-contributor-guide/README.md)：模块边界、Bazel 缓存、发布及验证。

本工具只管理 Skill。它不会运行 Skill 正文中的命令，也不会安装 CLI、MCP 或 Skill 的运行依赖。包没有结构化依赖声明或完整的补充声明时，普通项目安装将其依赖状态记录为“未知”。
