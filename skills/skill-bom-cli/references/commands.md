# 命令与工作流程

按 [Skill 入口](../SKILL.md)选定二进制。以下示例中的 `skill-bom …` 用选定的绝对路径调用。用 `--help` 或 `<子命令> --help` 查看当前版本接受的参数。

| 命令 | 用途 |
| --- | --- |
| `init` | 创建最小的 `skills.toml`，保留已有文件 |
| `validate` | 校验声明、来源组合和配置引用，无需访问凭据库或服务 |
| `lock [--skill <技能目录>]` | 解析项目或单个本地技能的依赖并写锁 |
| `update [alias]` | 请求升级全部依赖或指定根依赖，写入项目锁 |
| `sync [alias] [--dry-run]` | 解析升级、校验内容和部署，部署成功后写项目锁 |
| `install [--locked] [--frozen] [--dry-run]` | 部署已验证的内容，沿用锁定版本 |
| `install-deps <技能目录> [--dry-run] [--locked\|--update]` | 将本地技能的依赖安装到同级目录 |
| `tree` / `why <package>` | 查看依赖图或指定包的引入路径 |
| `list` / `verify` | 查看安装记录，校验内容与当前锁的偏差 |
| `bom --from lock\|installed` | 导出项目或全局的物料清单 |
| `bom --skill <技能目录>` | 导出单个技能的锁定物料清单 |
| `schema manifest\|package\|lock\|bom\|installed\|error` | 导出版本化的 JSON Schema |
| `auth login/status/logout` | 管理按来源保存的账号，详见[身份验证](authentication.md) |

通用选项包括 `--manifest PATH`、`--global`、`--target PATH`、
`--agent universal|codex|claude-code|cursor|relayagent`、`--offline`、
`--strict-metadata` 和 `--format text|json`。`--format spdx-json` 仅供 `bom` 使用。

## 首次安装

新项目可先运行 `skill-bom init`，需要保存目标预设时可用 `skill-bom init --agent relayagent`。编辑或确认[依赖声明](configuration.md)后运行以下命令。

```sh
skill-bom validate
skill-bom lock
skill-bom install --locked --dry-run
skill-bom install --locked
skill-bom verify
```

确认输出中的声明、锁文件和目标路径。只做声明校验时，运行 `validate` 即可，详见[声明校验与诊断](configuration.md#声明校验与诊断)。
后续执行 `list`、`verify` 和安装视图 BOM 时沿用相同的作用域及 Agent 或目标。
普通 `install` 沿用已有锁，无锁时解析并在实际安装前写锁。`--locked` 要求锁与声明匹配。
`--frozen` 等同于按锁且离线，要求已验证的完整缓存。在线发现缓存损坏时会重新获取并按锁校验。
预览会显示增删、替换及冲突，可以填充缓存，目标和锁保持原样。发生冲突时先按[恢复流程](troubleshooting.md#安装失败后的恢复)处理。

## 本地技能的依赖

```sh
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml --dry-run
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml
skill-bom lock --skill "./local skills/codehub-mr-review" --manifest skills.toml
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml --locked
```

本地目录名应与 `SKILL.md` 中的名称一致。直接和传递依赖平铺到该目录的父目录。
声明提供全部根依赖，`--manifest` 或 `--global` 选定注册表、来源映射和补充元数据，具体优先级见[依赖声明](configuration.md#技能依赖声明)。
先核对依赖声明与同级目录，跳过无声明、无依赖或依赖已齐全的技能。`LOCAL_DECLARATION` 表示本地技能没有依赖声明，应跳过安装。
预览可以填充缓存，成功后显示声明路径、目标和新增、恢复、替换、复用或冲突结果。
若预览中途失败，报告本地声明与原先选定的目标，同时保留错误码，注明计划和部署各自完成到哪一步。

- **直接安装**使用 `install-deps`，同一声明的重复安装沿用目标记录中的版本。改动声明后可用 `--update` 重新解析。解析尝试兼容其他本地技能共用的版本及已托管目录；单个技能不再使用的依赖仍留在同级目录。直接安装忽略 `skill.lock`。
- **按锁安装**先用 `lock --skill` 独立于目标解析完整依赖图，生成技能目录内的 `skill.lock`。该命令可填充缓存。将锁与声明一起交付，使用相同来源配置执行 `install-deps --locked`，验证并部署锁定内容，跳过候选版本查询。可加 `--dry-run` 和 `--offline`；`--locked` 与 `--update` 互斥。锁缺失或声明变化时按[恢复流程](troubleshooting.md#安装失败后的恢复)处理。

两种模式成功后都更新同级目录的 `.skill-bom/state.json`，包括空依赖声明。已安装的内容通过校验后可直接复用，即使缓存为空。
所需托管目录完全缺失时可恢复；离线恢复需要已验证的缓存。目录内容修改、部分缺失、同名未托管目录、目标已有项目安装记录或共享版本冲突时会阻止部署。

## 版本更新与同步

`lock` 优先保留兼容的锁定版本，解析新版本时优先选满足约束的较高版本并按需回溯。默认排除预发布版本，除非约束明确纳入。
只有用户要求升级时才使用 `update` 或 `sync`。省略别名时升级所有根依赖及可升级的传递依赖。指定根别名时放开该依赖的版本偏好，其余版本仅在约束需要时改变。
`update` 只改锁。`sync [alias] --dry-run` 预览新增、替换、删除与冲突，可以填充缓存。确认后运行 `sync [alias]`，该命令在线查询版本并在部署成功后写锁。若部署完成但写锁失败，按错误中的对账提示重试。

用 `tree` 查看根依赖及传递依赖，用 `why <package>` 查询引入路径。名称有歧义时，传入完整的 PackageId。若约束冲突或出现循环，记录命令返回的依赖链。

## 审计与 BOM

```sh
skill-bom bom --from lock --format json
skill-bom bom --from installed --format spdx-json
skill-bom bom --skill ./code-review --format spdx-json
```

项目和全局模式默认使用 `--from lock`。锁定视图可在部署前离线导出；安装视图检查目标内容，发现漂移仍输出诊断 BOM 并返回退出码 1。
CLI 将清单写到 stdout。需要文件时，将 stdout 保存到用户指定的 UTF-8 文件并检查退出码，stderr 中的诊断应单独保留。
`bom --skill` 只支持锁定视图，从该目录的 `skill.lock` 读取依赖，以 `SKILL.md` 中的名称作为根，省略 `--manifest`、`--global`、`--target` 和 `--agent`。
它可在安装前离线导出 JSON 或 SPDX JSON。对同一锁用 `--timestamp RFC3339` 或 `SOURCE_DATE_EPOCH` 固定时间，可复现导出。

原生 BOM 记录包与依赖边、请求约束、版本或完整 revision、来源链、摘要及证据范围、许可证、元数据完整性和用户补充声明。缺少依赖元数据时显示未知，可用 `--strict-metadata` 要求完整声明。
SPDX 固定为 2.3 JSON。文档以 `DESCRIBES` 指向根项目或技能，依赖关系使用 `DEPENDS_ON`。未知许可证为 `NOASSERTION`，`filesAnalyzed` 为 `false`。
归档摘要可作包校验和，内容树摘要记录在扩展说明中。输出不会创建未经注册的 `pkg:skill` PURL。ClawHub 的历史扫描信息不会随离线导出刷新。
