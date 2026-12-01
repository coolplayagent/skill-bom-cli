# 能力介绍

`skill-bom` 是面向 Agent Skill 的依赖管理 CLI：解析并锁定 Skill 依赖，把不可变内容安装到 Agent 发现目录，并导出可审计的 JSON 或 SPDX 2.3 软件物料清单（BOM）。它把软件供应链中的“声明、锁定、安装、审计”实践带入 Skill 生态，使 Skill 依赖从文档约定变成可执行、可核验的交付契约。

本章以仓库当前实现为准。工具提供 Rust CLI 和配套的 CLI Skill，支持 Git、HTTPS 归档、ClawHub 和华为 AgentCenter 四种依赖来源。

## 为什么需要依赖管理

Agent 与 Skill 生态快速增长，但 Skill 的分发与组装长期依赖人工复制粘贴。缺少统一的依赖协议会带来四类问题：

| 问题 | 表现 |
| --- | --- |
| 依赖无法统一声明 | Skill 包内没有规范字段说明“依赖谁、来自哪里、哪个版本”，使用者只能依据 `SKILL.md` 或 README 手工拼装。 |
| 传递依赖无法解析 | 多层嵌套依赖（A 依赖 B、B 依赖 C）完全依靠人工推理，中间组件升级或替换时容易漏装、错装。 |
| 安装结果不确定 | 缺少 lockfile 机制，同一 Skill 在不同机器、不同时间可能解析出不同版本，交付不可复现。 |
| 审计缺少证据 | Skill 来自多个市场与仓库，缺少内容完整性校验、来源证明、许可证与依赖清单，难以开展治理审计。 |

skill-bom 将声明、锁定和安装记录分开。项目依赖使用 `skills.toml` 和 `skills.lock`，单个 Skill 的依赖写在包内并可用 `skill.lock` 固定。安装目标中的 `.skill-bom/` 记录本机部署事实，BOM 可按需导出。

## 核心能力

### 统一依赖声明

- Skill 作者可在同级 `skill.toml` 声明包信息和依赖，也可用 `SKILL.md` 的 YAML 字段 `metadata.dependencies.skills` 声明依赖名称和版本约束。
- `skills.toml` 声明项目根依赖、注册源和安装目标，也可以通过 `[skill_sources]` 将 YAML 中的依赖名称映射到注册源中的包。
- Skill 自身的版本推荐写在 `SKILL.md` 的 `metadata.version`。使用 `skill.toml` 时可在 `[package].version` 提供版本，两处同时填写时必须一致。

### 多源获取

| 来源 | 字段组合 | 约束 |
| --- | --- | --- |
| Git | `git` + `version` 或 `rev` | 可选 `subdir`；锁定到精确 commit，递归解析时读取包内声明。 |
| HTTPS 归档 | `url` + 精确 `version = "=x.y.z"` + 64 个十六进制字符的 `sha256` | 可选 `subdir`，用摘要校验下载的归档字节。 |
| ClawHub | `registry` + `package = "@owner/slug"` + `version` 或 `tag` | 由注册源解析版本，不支持 `subdir`。 |
| 华为 AgentCenter | `registry` + 以稳定 `skillId` 为值的 `package` + `version` | ZIP 根目录或唯一顶层目录可包含 `SKILL.md`，也可用 `subdir` 显式选择目录。新锁只考虑详情接口返回的最新版本。 |

项目依赖需要指定一种来源，`version`、`rev` 和 `tag` 按来源规则使用。为本地 Skill 生成锁或安装依赖时，使用明确声明的来源和用户选择的来源映射。缺少来源时，默认从华为 AgentCenter 按稳定 `skillId` 查找，优先使用 `skill.toml` 中依赖项的 `package`，否则使用依赖名。Registry 别名未配置时，若已声明有效的 `skillId` 和 SemVer 约束，也使用该默认来源。细节见[本地 Skill 安装](../02-user-guide/03-installation.md#补齐本地-skill-的依赖)和 [AgentCenter 接入说明](../02-user-guide/04-agentcenter.md)。

### 递归解析与冲突处理

解析直接与间接依赖，依据 SemVer 约束回溯求解，检测版本冲突、依赖环与来源约束不一致，并给出可解释的冲突链。解析规模受资源上限约束，超过上限时以 `RESOURCE_LIMIT` 失败，不返回空依赖集或成功结果。

### 锁定与可复现

项目用 `skills.lock` 固定精确版本或 Git revision、内容摘要与依赖图。普通 `install` 沿用已有锁，没有锁时生成。单个 Skill 用 `lock --skill <skill-directory>` 生成同目录的 `skill.lock`，再用 `install-deps --locked` 安装锁中的内容。两种按锁安装都校验有效声明的摘要，声明变化后须重新生成对应的锁。

### 事务化安装

- 安装前验证依赖内容，使用同文件系统暂存、独占锁和事务日志部署。部署失败时支持回滚，中断后由后续写操作恢复。
- `install-deps` 将直接和传递依赖安装到本地 Skill 的同级目录。默认按声明和安装记录选择版本，`--locked` 使用该 Skill 的 `skill.lock`，`--update` 可在直接安装模式中重新解析。
- 同级 Skill 共享 `.skill-bom/state.json`。内容和版本相符的依赖可以复用，版本要求或目标目录冲突时保留现有安装并报错。
- 支持离线安装，以及用 `--dry-run` 预览变更。已验证的缓存可供后续安装使用。

### 审计与解释

- `tree` 展示依赖图，`why <package>` 解释某个包的引入路径。
- `list` 查看安装记录，`verify` 校验现场内容是否漂移。
- `bom` 导出项目或全局的锁定视图和安装视图。用 `bom --skill <skill-directory>` 可导出单个 Skill 的锁定视图。两种范围都支持 JSON 和 SPDX 2.3。

## 交付链路

```text
项目声明  skills.toml                → skills.lock → 项目或全局目标
Skill 声明  skill.toml / SKILL.md    → skill.lock  → 该 Skill 的同级目录
```

| 产物 | 位置 | 是否入库 | 作用 |
| --- | --- | --- | --- |
| `skills.toml` | 项目根目录 | 是 | 声明根依赖、注册源、安装目标和可选的 Skill 来源映射 |
| `skills.lock` | 与项目声明同级 | 是 | 固定项目的解析结果与内容摘要 |
| `skill.lock` | 与本地 Skill 的 `SKILL.md` 同级 | 按需 | 供单个 Skill 按锁安装和导出 BOM |
| `.skill-bom/state.json` | 安装目标目录内 | 否 | 记录本机安装结果。为同级 Skill 补齐依赖时共用一份记录 |
| BOM | 由调用方保存导出结果 | 按需 | 成分、依赖关系、来源、摘要和许可证的审计证据 |

本地 Skill 可直接运行 `install-deps` 补齐依赖，无需先生成 `skill.lock`。项目和全局环境可通过 `bom --from lock` 查看锁定内容，通过 `bom --from installed` 查看安装记录与漂移。单个 Skill 的 BOM 从 `skill.lock` 导出，生成锁后即可在安装前导出。

## 依赖协议

### 在 skill.toml 中声明包和依赖

```toml
schema_version = 1

[package]
name = "code-review"
version = "1.2.0"
description = "代码评审组合能力"
license = "Apache-2.0"

[dependencies.enterprise-review]
registry = "huawei"
package = "review-skill-id"
version = ">=1.2.3"
```

`schema_version` 和 `[package].name` 必填。版本填在 `metadata.version` 或 `[package].version` 中，使用完整 SemVer。依赖项的 `version` 使用对应来源支持的版本约束。示例中的 `package` 填 AgentCenter 的稳定 `skillId`。

### 在 SKILL.md 中声明依赖

```yaml
---
name: code-review
description: 整理代码评审结果。
metadata:
  version: "1.2.0"
  dependencies:
    skills:
      - name: enterprise-review
        version: ">=1.2.3"
---
```

`metadata.version` 始终使用字符串。`metadata` 中的自定义字段可以保留映射、列表和标量。YAML 依赖列表中的名称须与依赖包的 `SKILL.md` 名称一致。若同时提供非空 TOML 依赖表和 YAML 依赖列表，两处的依赖名称、来源身份和 SemVer 比较条件必须一致，否则报 `DEPENDENCY_DECLARATION_CONFLICT`。兼容性和完整示例见[依赖声明指南](../02-user-guide/01-declarations.md)。

### 在 skills.toml 中配置项目与来源映射

```toml
schema_version = 1

[project]
name = "team-agent"

[install]
target = "./skills"

[registries.huawei]
kind = "agentcenter"
url = "https://agent.huawei.com"

[dependencies.review]
git = "https://github.com/example/agent-skills.git"
subdir = "skills/code-review"
version = "=1.2.0"

[skill_sources.enterprise-review]
registry = "huawei"
package = "review-skill-id"
```

包内使用 `registry = "huawei"` 时，解析根 `skills.toml` 的 `[registries.huawei]`。项目解析用 `[skill_sources.enterprise-review]` 将 YAML 依赖名映射到同一个 Registry 包。本地 Skill 也可通过 `--manifest PATH` 或 `--global` 使用用户选定的来源配置。

## 命令与安装目标

| 命令 | 用途 |
| --- | --- |
| `init` | 创建最小声明，不覆盖已有文件 |
| `validate` | 校验项目 TOML、来源组合和配置引用 |
| `lock [--skill <skill-directory>]` | 解析依赖图，生成项目的 `skills.lock` 或单个 Skill 的 `skill.lock` |
| `install` | 按锁部署；无锁时创建锁 |
| `install --locked` | 要求锁与声明摘要匹配，否则失败 |
| `install --frozen` | 禁止网络，只使用缓存与已有锁 |
| `install --dry-run` | 输出安装计划，不修改目标或锁 |
| `install-deps <skill-directory>` | 为现有本地 Skill 补齐同级依赖，支持 `--dry-run`，其中 `--locked` 和 `--update` 互斥 |
| `update [alias]` / `sync [alias]` | 升级版本并写锁；`sync` 同时部署 |
| `tree` / `why <package>` | 查看依赖图与引入路径 |
| `list` / `verify` | 查看安装记录及内容漂移 |
| `bom [--skill <skill-directory>]` | 导出项目或全局的锁定或安装 BOM，或从单个 Skill 的锁导出 BOM |
| `schema <kind>` | 导出版本化 JSON Schema |
| `auth login` / `auth status` / `auth logout` | AgentCenter 登录与按 origin 隔离的凭据管理 |

项目作用域与全局作用域独立。`--agent` 选择客户端预设，`--target` 选择自定义目录，二者互斥。优先级为命令行、声明文件、默认 `universal`。本地 Skill 安装由 Skill 所在目录确定目标。

| 预设 | 项目目标 | 全局目标 |
| --- | --- | --- |
| `universal`（默认）/ `codex` | `.agents/skills/` | `~/.agents/skills/` |
| `claude-code` | `.claude/skills/` | `~/.claude/skills/` |
| `cursor` | `.cursor/skills/` | `~/.cursor/skills/` |
| `relayagent` | `.skills/` | `~/.relay/skills/` |

一个目标只由一个环境管理；不要让另一个 Agent 同时读取正在替换的多个 Skill 目录。

## 核验与审计

```bash
skill-bom lock
skill-bom install --locked
skill-bom verify
skill-bom bom --from installed --format spdx-json
```

`verify` 逐包校验现场内容，检测到漂移时退出码为 1。`bom` 可用 `--timestamp RFC3339` 或 `SOURCE_DATE_EPOCH` 固定生成时间，便于构建复现与版本间比对；SPDX 输出遵循 2.3 规范，文件级校验范围与包级摘要分开表达。

配套 CLI Skill 指引 Agent 在使用本地 Skill 前检查其依赖声明。如果同级目录缺少已声明的依赖，先运行 `install-deps` 补齐，有 `skill.lock` 时使用 `--locked`。也可以手动锁定、安装和导出单个 Skill 的 BOM。

```sh
skill-bom lock --skill ./code-review --manifest skills.toml
skill-bom install-deps ./code-review --manifest skills.toml --locked
skill-bom bom --skill ./code-review --format json
skill-bom bom --skill ./code-review --format spdx-json
```

退出码约定：`0` 完成、`1` 确定失败或漂移、`2` 无效输入或资源不足、`130` 用户中断。使用 `--format json` 时，成功结果写 stdout，日志与结构化错误写 stderr。

## 安全边界与资源上限

工具只处理内容与事实，不获得执行权限：

- 不执行 Skill 内容，不运行仓库脚本或 Git Hook。
- 不安装 Skill 运行时工具或系统依赖。
- 不读取或修改 MCP Server 配置。
- 不向注册源发布包，也不修改上游内容。
- Git 源不检出工作区，只归档并提取选中树，检测 gitlink 与 LFS 指针。

| 维度 | 设计上限 |
| --- | --- |
| 依赖包 | 256 个 |
| 候选项 | 2,048 个 |
| 解析路径 / 回溯步数 | 10,000 |
| 注册源分页 | 64 页 |
| 归档 | 压缩 64 MiB / 解压 128 MiB / 4,096 个文件 |
| 进程输出 | stdout 128 MiB / stderr 64 KiB；单次操作 90 秒 |

## 相关链接

- [README](https://github.com/coolplayagent/skill-bom-cli/blob/main/README.md)
- [在线文档](https://coolplayagent.github.io/skill-bom-cli/)
- [下一章：入门](../01-getting-started/README.md)
- [命令与退出码](../03-reference/01-commands.md)
- [文件格式](../03-reference/02-file-formats.md)
- [BOM 与审计](../03-reference/03-bom.md)
- [工程能力页](https://codeskill.rnd.huawei.com/#engineering)
- 内部代码仓：`https://open.codehub.huawei.com/innersource/RelayAgent_G/skill-bom-cli`
