# 声明来源与包元数据

每个依赖都指定来源。ClawHub 需要注册表别名和 `@owner/slug`；[AgentCenter](04-agentcenter.md) 需要注册表别名、稳定 `skillId` 和 W3 令牌；Git 需要仓库地址，可带 Skill 子目录；HTTPS 归档需要稳定 URL、精确 SemVer 和完整 SHA-256。不要从搜索结果推断包身份。

```toml
schema_version = 1
[project]
name = "team-agent"
[install]
target = "./skills"
[registries.clawhub]
kind = "clawhub"
url = "https://clawhub.ai"
[dependencies.review]
registry = "clawhub"
package = "@team/review"
version = "^1.2"
[dependencies.release]
git = "https://github.com/team/skills.git"
subdir = "release"
version = "~2.1"
tag_pattern = "release-v{version}"
```

发布者可在 Skill 根目录加入 `skill.toml`，以 `[package]` 声明名称、版本、描述、许可证，以 `[dependencies.alias]` 声明直接 Skill 依赖。传递依赖中的 Registry 别名必须由根项目配置；远端包不能更改用户的 Registry 设置。未知字段和非法来源组合会被拒绝。

包自身的版本推荐写在 `SKILL.md` 的 YAML frontmatter 中，例如 `metadata: {version: "1.2.0"}`。包含 `skill.toml` 的包必须在 `metadata.version` 或 `[package].version` 中提供版本。仅在 YAML 中声明依赖的包可以省略自身版本。提供的版本必须是完整 SemVer，并与选定的发布版本一致。两处都填时，值也必须一致。frontmatter 顶层的 `version` 是辅助信息，和选定的发布版本不一致时只产生诊断。按 Git revision 锁定时使用完整提交标识。依赖条目的版本约束各自声明。需要兼容旧版 CLI 时，可在 `skill.toml` 保留一致的 `[package].version`。

旧 Skill 仍可安装。若确知其完整依赖，在根声明中用 `[[package_metadata]]` 精确匹配来源和版本，并设 `complete = true`。补充声明进入锁文件和 BOM。已有上游依赖声明的包不能使用补充声明。示例见[设计规范](https://github.com/coolplayagent/skill-bom-cli/blob/main/codespec/design/skill-bom-cli.md)。

Registry 的 `token_env` 只指定环境变量名；凭据值不进入声明、锁或 BOM。ClawHub 使用 Bearer，AgentCenter 使用 `X-Auth-Token`。Git SSH 使用本机 Git 凭据。归档必须使用 HTTPS（本机回环测试除外）。

AgentCenter 的 `token_env` 可省略；`https://agent.huawei.com` 会使用
`skill-bom auth login` 保存的登录态。非空显式环境变量优先，自定义 Registry
必须使用显式 token。验证配置不读取凭据库。

## 在 SKILL.md 中声明依赖

在 YAML frontmatter 中设置 `metadata.dependencies.skills`。使用此列表时可以省略 `skill.toml`。

```yaml
---
name: document-workflow
description: Parse and summarize documents.
metadata:
  dependencies:
    skills:
      - name: document-parser
        version: ">=1.2.0"
      - name: text-summarizer
        version: ">=2.0.1"
---
```

在用户的 `skills.toml` 中为每个名称配置唯一的 Registry 包，直接依赖和传递依赖共用这些映射。依赖条目的 `name` 必须与解析到的 `SKILL.md` 中的 `name` 一致。Registry 别名在 `[registries]` 中声明。AgentCenter 使用稳定的 Skill ID，可指定 `subdir`。ClawHub 使用 `@owner/slug`。

```toml
[registries.hub]
kind = "clawhub"
url = "https://clawhub.ai"

[skill_sources.document-parser]
registry = "hub"
package = "@example/document-parser"

[skill_sources.text-summarizer]
registry = "hub"
package = "@example/text-summarizer"
```

`skills: []` 明确声明没有依赖。若既无 `skill.toml` 又无 YAML 列表，普通模式标记为未知，`--strict-metadata` 要求完整的补充声明。`skill.toml` 只包含包信息时可以配合 YAML 列表使用。若同时提供非空 `[dependencies]` 和 YAML 列表，两处的依赖名称、来源身份及解析后的 SemVer 比较条件必须一致，比较条件的顺序可以不同。

部分 Agent Skills 客户端只接受字符串类型的 `metadata` 值。面向这些客户端的包可在 `skill.toml` 中声明依赖。skill-bom 将原有的字符串 `metadata.dependencies` 视为普通元数据。结构化声明要求 `dependencies` 和每个 `skills` 条目使用 YAML 映射。`metadata` 下的自定义字段保留原有类型，支持映射、列表和标量。`metadata.version` 始终要求字符串，包括没有依赖声明的 Skill。

[上一篇：使用指南目录](README.md) · [下一篇：版本解析](02-resolution.md)
