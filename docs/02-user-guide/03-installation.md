# 安装、离线与漂移

项目与用户全局作用域独立。项目默认把 Skill 复制到声明旁的 `.agents/skills/`，全局默认使用 `~/.agents/skills/`；声明、锁与缓存保存在 skill-bom 自身目录。`--agent` 选择客户端预设，`--target PATH` 选择自定义目录，二者互斥。完整路径及迁移规则见 [Agent Skills 兼容](05-agent-skills.md)。一个目标只能由一个环境管理。不要让另一个 Agent 同时读取正在替换的多个 Skill 目录。

```sh
skill-bom install --locked
skill-bom --offline install --locked
skill-bom install --frozen
skill-bom install --dry-run
skill-bom sync --dry-run
skill-bom sync
skill-bom sync my-alias
skill-bom verify
```

`--frozen` 等同于锁定且离线。离线只使用已经验证的缓存；缺失或损坏会失败，不访问网络。在线缓存损坏会重新获取并按锁摘要验证。安装先取得和验证全部内容，再在目标文件系统暂存；独占锁、备份和事务日志支持失败回滚与下次写操作恢复。

`sync` 一次完成升级和安装，只有部署成功才更新锁。预览允许下载到缓存，但不改变目标和锁；预览中的冲突使命令返回失败。同步不能与 `--offline` 合用。若部署成功而写锁失败，安装记录可能暂时领先于旧锁；重新运行 `sync` 可修复。

非本工具管理的目录不会被覆盖。本工具管理的 Skill 若被用户修改，也会阻止替换或删除；先审查本地修改，再决定如何处理。`list` 显示安装记录，`verify` 检测缺失、修改和与当前锁文件的差异。删除只作用于本环境以前管理、现在不再需要且未被修改的包。

## 补齐本地 Skill 的依赖

```sh
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml --dry-run
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml
```

命令从本地 Skill 的 `skill.toml` 或 `SKILL.md` 读取依赖，将直接和传递依赖平铺到该 Skill 的父目录。目录名应与 `SKILL.md` 的 `name` 一致。预览输出声明路径、目标和新增、替换、复用或冲突结果，允许填充缓存。

`--manifest PATH` 读取用户批准的 Registry、`[skill_sources]` 和补充元数据。`--global` 改为读取用户配置目录的 `skills.toml`。两种入口都只使用来源配置，项目根依赖和部署设置不参与此次安装。归档和 Git 依赖可以通过包声明直接指定来源。子命令使用当前路径确定目标，不接受 `--target` 或 `--agent`。

同级目录的 `.skill-bom/state.json` 记录每次成功安装的声明摘要和依赖锁定结果，包括空声明。重复执行沿用锁。声明变化时使用 `--update` 重新解析，优先复用兼容的已锁定依赖。更新可以替换其他本地 Skill 和本次解析范围之外的包都不再使用的依赖。解析会尝试满足其他本地 Skill 的已锁定版本和已托管目录约束，找不到兼容的版本时会报冲突。托管目录已漂移、同名未托管内容或目标已有项目安装记录也会阻止安装。依赖从声明移除后仍会保留在同级目录。离线运行可复用已验证的锁定内容，新声明涉及的候选与内容须已锁定和缓存。使用 `--strict-metadata` 可要求每个依赖都具备完整声明。

[上一篇：版本解析](02-resolution.md) · [下一篇：AgentCenter](04-agentcenter.md)
