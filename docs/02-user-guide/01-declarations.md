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

包自身的版本推荐写在 `SKILL.md` 的 YAML frontmatter 中，例如 `metadata: {version: "1.2.0"}`。使用 `skill.toml` 时，嵌套的 `metadata.version` 和 `[package].version` 至少要填一处，且值必须是完整 SemVer。两处都填时必须一致。选定的发布版本仍须与包内版本一致。frontmatter 顶层的 `version` 是辅助信息，和选定的发布版本不一致时只产生诊断。按 Git revision 锁定时使用完整提交标识。依赖条目的版本约束仍需各自声明。需要兼容旧版 CLI 时，可在 `skill.toml` 保留一致的 `[package].version`。

旧 Skill 仍可安装。若确知其完整依赖，在根声明中用 `[[package_metadata]]` 精确匹配来源和版本，并设 `complete = true`。补充声明进入锁文件和 BOM；它不能覆盖上游已有的 `skill.toml`。示例见[设计规范](https://github.com/coolplayagent/skill-bom-cli/blob/main/codespec/design/skill-bom-cli.md)。

Registry 的 `token_env` 只指定环境变量名；凭据值不进入声明、锁或 BOM。ClawHub 使用 Bearer，AgentCenter 使用 `X-Auth-Token`。Git SSH 使用本机 Git 凭据。归档必须使用 HTTPS（本机回环测试除外）。

AgentCenter 的 `token_env` 可省略；`https://agent.huawei.com` 会使用
`skill-bom auth login` 保存的登录态。非空显式环境变量优先，自定义 Registry
必须使用显式 token。验证配置不读取凭据库。

[上一篇：使用指南目录](README.md) · [下一篇：版本解析](02-resolution.md)
