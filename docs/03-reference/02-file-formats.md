# 声明、锁和安装记录

`skills.toml` 保存用户期望，`skill.toml` 保存发布者的包元数据。项目模式要求显式来源。本地 Skill 的生成锁和安装命令支持 [默认来源](../02-user-guide/03-installation.md#补齐本地-skill-的依赖)。完整样例见 [examples/skills.toml](https://github.com/coolplayagent/skill-bom-cli/blob/main/examples/skills.toml) 和 [examples/skill.toml](https://github.com/coolplayagent/skill-bom-cli/blob/main/examples/skill.toml)。可通过 `skill-bom schema manifest|package|lock|bom|installed|error` 查看各文件格式的 Schema。仓库也保留对应的 [JSON Schema](https://github.com/coolplayagent/skill-bom-cli/blob/main/schemas/manifest.schema.json)。

`skills.lock` 是稳定排序的 JSON，记录格式/解析语义版本、声明摘要、根与传递依赖边、包身份、精确版本或 revision、来源证据、内容清单和部署目录。它不包含凭据、临时签名 URL、用户名或绝对安装路径。不同包即使名称相同也保留不同身份，部署前必须解决目录冲突。

`skill.lock` 使用同一 JSON Schema，作用域是一个本地 Skill。它与该 Skill 的 `SKILL.md` 同级，记录其有效依赖声明的摘要以及完整的锁定依赖图。每个 Skill 各自持有锁文件，同级安装目标共用一份 `.skill-bom/state.json`。

内容树摘要 `skill-tree-sha256-v1` 对排序后的相对路径、文件长度及文件 SHA-256 作固定编码；时间戳和压缩方式不参与。归档 SHA-256、ClawHub 上游摘要和本地树摘要各有不同范围，不能混用。文件权限在安装事实中另行记录。

AgentCenter 的锁定来源使用 Registry URL、稳定 `skillId` 和显式 `subdir` 作为身份；归档 SHA-256 是本地下载证据，不代表服务端签名或逐文件摘要。配置与版本限制见[使用指南](../02-user-guide/04-agentcenter.md)。

目标内 `.skill-bom/` 记录所有权、已部署包和事务状态。它是本机事实，不应当代替提交到仓库的锁文件。BOM 是显式导出物，也不隐式修改声明或锁。未知主版本的锁不会被自动降级。

`[install].agent` 接受 universal、codex、claude-code、cursor、relayagent，
与 `target` 互斥。未设置 agent 的既有声明保持原摘要序列化形状。
Skill 内容另须通过 [Agent Skills 校验](../02-user-guide/05-agent-skills.md)；
标准入口提供技能名称和描述，也可以通过 `metadata.dependencies.skills` 声明依赖；`skill.toml` 和精确来源补充也可提供依赖声明。

[上一篇：命令](01-commands.md) · [下一篇：BOM](03-bom.md)
