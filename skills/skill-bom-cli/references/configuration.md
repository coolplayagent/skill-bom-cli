# 配置与文件格式

`skills.toml` 声明项目根依赖、注册表和安装目标。`skill.toml` 描述发布者的技能包和依赖。
使用 `skill-bom schema manifest|package|lock|installed|bom|error` 查看机器可读格式。
凭据通过[身份验证](authentication.md)管理，声明、锁、BOM 和技能内容只保存非秘密数据。

## 声明校验与诊断

```sh
skill-bom validate --manifest "./config/skills.toml" --format json
```

`validate` 只检查本地声明。成功时 stdout 返回 `valid: true` 和 `manifest_digest`，stderr 打印实际声明、锁和安装目标。
报告中按依赖别名列出来源与版本或 revision。注册表来源先由 `registry` 找到根级 `[registries.<别名>]`，再以 `kind` 区分 AgentCenter 和 ClawHub。
Git 看 `git` 和 `rev` 或 `version`，HTTPS 归档看 `url`、精确版本和完整 SHA-256。可用 `lock` 另行验证解析和获取，只有用户要求时才执行。

声明无效时，`validate` 遇到首个错误即退出。记录进程退出码和 stderr 中的 `code`、`message`，以正在校验的文件为准。
需要全面排查时，静态检查根配置和每条依赖，报告依赖别名、字段、问题和修法。需要用 CLI 确认后续诊断时，逐项处理临时副本中的已知错误并重新校验，保留相对路径含义。只有用户要求修正时才编辑原声明。

| 错误码 | 字段与处理 |
| --- | --- |
| `REGISTRY` | 若项目依赖引用的 `registry` 别名未定义，在根级 `[registries.<别名>]` 配置已确认的注册表，或改用指向同一可靠来源的已定义别名。 |
| `VERSION` | `version` 必须是 SemVer 约束。Git 发版使用 `version = "=1.0.0"` 匹配默认的 `v1.0.0` 标签，或加 `tag_pattern` 适配实际标签。直接写 `version = "v1.0.0"` 会返回 `VERSION`。 |
| `SOURCE_COMBINATION` | 每条依赖须选择一种来源，并按该来源选用允许的版本字段。Git 可用 `rev` 或 `version`。两者同时提供、两者皆缺或使用单独的 `tag` 字段都会被拒绝。需要固定到提交时，使用核实过的完整 Git 提交 ID 作为 `rev`。 |
| `TAG_PATTERN` | Git 自定义标签模式须和 `version` 一起使用，包含恰好一个 `{version}` 且不能以 `-` 开头。 |
| `ARCHIVE_CONFIG` | 归档必须写成 `version = "=x.y.z"` 并提供 64 个十六进制字符的 `sha256`。从已核验的归档字节取得真实摘要。 |

校验成功只表明声明符合规则。上游访问、版本可用性、实际归档摘要和目标状态需各自在解析或部署阶段确认。

## 注册表和项目声明

```toml
schema_version = 1

[project]
name = "example"

[install]
agent = "universal"

[registries.market]
kind = "agentcenter"
url = "https://agent.huawei.com"
# token_env = "AGENTCENTER_TOKEN"

[dependencies.review]
registry = "market"
package = "explicit-skill-id"
version = "=1.2.3"
```

AgentCenter 的 `package` 使用已确认的稳定 `skillId`。ZIP 可在根目录或唯一顶层目录提供 `SKILL.md`，也可用 `subdir` 明确选择包根。
新锁只能选择详情接口报告的最新 SemVer。已有锁可按归档摘要复核精确版本。
ClawHub 注册表使用 `kind = "clawhub"`、HTTPS URL 和带所有者的 `package = "@owner/slug"`。ClawHub 的 `tag` 被解析为具体版本或固定提交，不支持 `subdir`。
在根声明的 `[registries]` 中定义别名，传递依赖也使用该配置。
`token_env` 只填写环境变量名，非空值优先于该来源的本地保存账号。

## Git 与 HTTPS 归档

每个依赖从 `registry`、`git` 和 `url` 中选择一种来源。

```toml
[dependencies.git-example]
git = "https://git.example.org/team/skills.git"
rev = "0123456789abcdef0123456789abcdef01234567"
subdir = "git-example"

[dependencies.archive-example]
url = "https://example.org/archive-example.tar.gz"
version = "=1.0.0"
sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
```

示例标识和校验值须换成真实值。Git 来源接受 HTTPS 或 SSH，凭据由 Git 管理。
`rev` 可指定提交、标签或分支，工具会锁定到完整提交。按发版标签解析时，用 `version` 指定 SemVer 约束，默认 `tag_pattern = "v{version}"`。
例如 `release-v1.2.3` 可用 `version = "=1.2.3"` 和 `tag_pattern = "release-v{version}"`。`version` 和 `rev` 互斥。
HTTPS ZIP 或 tar.gz 需要 `=x.y.z` 精确版本和完整的 64 个十六进制字符 SHA-256。对 Git 和普通归档，用 `subdir` 指定非根包目录。

## 技能依赖声明

每个包根必须有精确命名的 `SKILL.md`，其中 `name` 和 `description` 须符合 Agent Skills 规范。标准名称与目录名一致。客户端扩展及附带资源会原样保留。
`skill.toml` 中的 `[package]` 描述身份、许可证等信息，`[dependencies.<alias>]` 声明直接依赖，也可改用 `SKILL.md` 的 YAML 声明。

```yaml
---
name: document-workflow
description: 解析文档并生成摘要。
metadata:
  version: "1.2.0"
  dependencies:
    skills:
      - name: document-parser
        version: ">=1.2.0"
---
```

```toml
[registries.hub]
kind = "clawhub"
url = "https://clawhub.ai"

[skill_sources.document-parser]
registry = "hub"
package = "@team/document-parser"
```

YAML 依赖的 `name` 须与解析到的 `SKILL.md` 一致。`[skill_sources]` 映射可供直接和传递依赖共用。
本地技能的 `lock --skill` 和 `install-deps` 优先使用明确的来源与用户选定的来源映射。缺少来源时，默认查询华为 AgentCenter，
优先用已声明的 `package` 作为 `skillId`，否则用依赖名。若注册表别名未配置，声明提供有效的 `skillId` 和 SemVer 约束时也可使用这个默认来源。

有 `skill.toml` 时，完整 SemVer 版本须来自 `metadata.version` 或 `[package].version`，两处都填时须一致。
只用 YAML 声明依赖时可省略包自身版本。YAML 的 `metadata.version` 使用字符串。
同时提供非空 TOML 和 YAML 依赖列表时，双方的名称、来源身份及解析后的版本约束须一致，否则报 `DEPENDENCY_DECLARATION_CONFLICT`。
`skills: []` 显式表示无依赖。没有声明时，依赖完整性为未知。只有确知依赖时，才在根声明的 `[[package_metadata]]` 中按精确来源和版本补充，可用 `complete = true` 标记完整。
已有上游依赖声明的包不能使用补充声明。用 `--strict-metadata` 拒绝未知依赖元数据。

## 安装目标与作用域

| Agent | 项目目录，相对于项目声明 | 用户全局目录 |
| --- | --- | --- |
| `universal`（默认）、`codex` | `.agents/skills/` | `~/.agents/skills/` |
| `claude-code` | `.claude/skills/` | `~/.claude/skills/` |
| `cursor` | `.cursor/skills/` | `~/.cursor/skills/` |
| `relayagent` | `.skills/` | `~/.relay/skills/` |

`--manifest PATH` 选定项目声明。`--global` 选择全局声明、锁和用户目标。预设可用 `--agent` 或 `[install].agent`。
同一层的 Agent 与目标互斥，命令行优先于声明，最后使用默认预设。`--target` 相对于调用目录，`[install].target` 相对于声明文件。
用 `--target` 或 `install.target` 继续管理既有自定义目录。只改调用参数不会修改声明或锁；若改了声明，校验后重新锁定。
一次调用只选一个目标。`list`、`verify` 和安装视图 BOM 沿用安装时的选择。本地技能的安装目标由其父目录决定。

`SKILL_BOM_HOME` 可隔离测试的配置、缓存和全局安装路径，Agent 用户目录位于其中的 `home/`。系统凭据仍由密钥环保存，隔离路径不代表真实 Agent 会扫描它。

## 锁文件、摘要与安装记录

- `skills.lock` 是稳定排序的 JSON，记录格式及解析语义版本、声明摘要、精确版本或提交、依赖边、来源证据、文件清单和部署目录。未知的锁主版本不会自动降级。
- `skill.lock` 使用同一 Schema，范围为与它同级的本地技能，记录有效依赖声明摘要与完整锁定图。
- `.skill-bom/state.json` 保存目标所有权以及已部署的包。同一级的本地技能共享安装记录。事务相关文件也在目标的 `.skill-bom/` 内。
- `skill-tree-sha256-v1` 对排序后的相对路径、文件长度和文件 SHA-256 进行固定编码，时间戳和压缩方式不参与。归档 SHA-256、上游摘要与本地内容树摘要的证据范围不同。AgentCenter 归档摘要证明本次取得的字节，服务端签名和逐文件摘要需独立证据。
