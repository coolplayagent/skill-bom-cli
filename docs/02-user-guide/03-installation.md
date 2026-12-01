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
skill-bom lock --skill "./local skills/codehub-mr-review" --manifest skills.toml
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml --locked
```

命令从本地 Skill 的 `skill.toml` 或 `SKILL.md` 读取依赖，将直接和传递依赖平铺到该 Skill 的父目录。目录名应与 `SKILL.md` 的 `name` 一致。预览输出声明路径、目标和新增、恢复、替换、复用或冲突结果，允许填充缓存。

`--manifest PATH` 读取用户批准的 Registry、`[skill_sources]` 和补充元数据。`--global` 读取用户配置目录中的 `skills.toml`（如果存在）。生成锁和安装均优先使用依赖声明中明确指定的来源和所选配置中的技能映射。缺少来源时，默认到华为 AgentCenter 按 `skillId` 精确查找，优先使用 `skill.toml` 的 `package`，否则使用依赖名。Registry 别名未配置且声明提供了有效 `skillId` 和 SemVer 约束时，也使用该默认来源。身份验证方式见 [AgentCenter 使用指南](04-agentcenter.md)。

- **直接安装**使用 `install-deps`，按声明和当前目标的安装记录选择依赖。相同声明的重复安装沿用已安装的版本。声明变化时使用 `--update` 重解析，解析时会尝试兼容其他本地 Skill 使用的版本以及已托管目录。直接安装忽略 Skill 目录下的 `skill.lock`。
- **按锁安装**先使用 `lock --skill` 解析完整依赖图，在 Skill 自身目录下生成 `skill.lock`。生成锁只写锁文件，可填充内容缓存。将锁与声明一并提交，其他环境用相同的来源配置运行 `install-deps --locked`。命令验证锁与声明匹配，直接复用或获取锁中的精确内容，跳过候选版本查询。锁缺失或声明变化时，重新运行 `lock --skill`。可组合 `--dry-run` 或 `--offline`，其中离线安装要求精确内容已安装或已缓存。`--locked` 和 `--update` 互斥。

两种安装都会把成功安装的声明摘要和依赖版本合并写入同级目录的 `.skill-bom/state.json`，包括空声明。与其他本地 Skill 共用的依赖通过锁定内容校验后即可复用，缓存为空时也可离线复用。按锁安装与共享依赖的现有版本或目录冲突时，安装失败并保留原有记录和内容。按锁安装和 `--update` 都可以替换只有当前 Skill 使用、且其他保留的包不再使用的依赖。

当前 Skill 的托管依赖目录完全缺失时，两种安装都会恢复该目录。离线恢复需要已缓存的精确内容。托管目录内容修改或部分缺失、存在同名未托管内容或目标已有项目安装记录时，命令会报告冲突。依赖从声明移除后仍会保留在同级目录。使用 `--strict-metadata` 可要求每个依赖都具备完整声明。

[上一篇：版本解析](02-resolution.md) · [下一篇：AgentCenter](04-agentcenter.md)
