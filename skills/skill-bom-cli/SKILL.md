---
name: skill-bom-cli
description: 使用 skill-bom 命令行管理已声明的技能依赖。适用于处理 skills.toml 和 skills.lock、在项目或全局安装技能、在使用本地技能前补齐依赖、追溯来源、检查安装偏差，以及导出 JSON 或 SPDX 格式的物料清单。
metadata:
  version: "0.0.8"
---

# 技能依赖与物料清单命令行工具

## 选择可执行文件

以当前执行命令的环境为准。Linux、macOS 和 WSL 用 `uname -s` 和 `uname -m`，
Windows PowerShell 用 `[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture`。
在 WSL 中按 Linux 行选择。Apple Silicon 上若终端运行于 Rosetta，先切到原生 ARM64 终端使用随包资产。

| 当前环境 | 相对于本 `SKILL.md` 所在目录的发布包路径 |
| --- | --- |
| Linux / `x86_64` | `assets/Linux/X64/skill-bom` |
| Windows / `X64` | `assets/Windows/X64/skill-bom.exe` |
| macOS / `Darwin`、`arm64` | `assets/macOS/ARM64/skill-bom` |

只使用发布包中与当前平台匹配的二进制。将表中的相对路径拼到本技能目录的绝对路径下，
先运行 `--version`。POSIX shell 将该路径保存为 `SKILL_BOM` 并用 `"$SKILL_BOM" --version`，
PowerShell 保存为 `$SkillBom` 并用 `& $SkillBom --version`。
没有匹配项、文件缺失或 `--version` 执行失败时，立即停止使用本技能。报告当前系统和架构，
如有预期路径或错误，也一并报告。

版本检查成功后，以下命令及参考中的 `skill-bom …` 都用这个绝对路径调用，在用户选定的项目或作用域内执行。

## 使用流程

修改项目依赖时，读取用户选定项目中的 `skills.toml` 和已有的 `skills.lock`。使用可明确识别的来源，
例如带所有者名称的 ClawHub 包、具有明确 `skillId` 的 AgentCenter 注册表条目、Git 仓库及可选子目录，
或声明了确切版本和 SHA-256 校验值的 HTTPS 压缩包。不要从搜索结果或 `SKILL.md` 的自然语言描述推断来源。

对于 `https://agent.huawei.com`，用户可以运行 `skill-bom auth login`，将自己的 W3 凭据保存到系统密钥环。
对于 ClawHub 或自定义注册表，使用 `auth login --origin URL` 保存对应来源的账号和令牌。
每个来源保留一个账号，其他来源的登录状态不受影响。`auth status --all` 列出本地登录元数据，
`auth logout --origin URL` 仅注销指定来源。配置的 `token_env` 非空时，优先使用其中的令牌。
登录时使用隐藏输入，或通过有长度限制的标准输入提供密码或令牌。切勿让用户将密码或令牌粘贴到对话、命令参数、
声明文件或锁文件中。具体输入方式和过期规则见[身份验证](references/authentication.md)。

为兼容议题 #4 中报告的内网证书链，W3 登录和 AgentCenter 的 HTTPS 请求默认使用
`AGENTCENTER_VERIFY_TLS=false`。此设置会关闭证书和主机名校验，可能导致凭据和内容被截获。
将 `AGENTCENTER_VERIFY_TLS` 设为 `true` 可要求校验，遇到不受信任的证书链时会报 `NETWORK_TLS`。
其他 HTTPS 来源仍执行严格校验。在受信内网之外使用此兼容模式前，应先阅读[身份验证](references/authentication.md)。

- 使用 `validate` 校验声明，用 `lock` 解析完整的依赖图。
- 仅在用户要求升级时使用 `update [alias]`。普通 `install` 沿用锁定版本。
  使用 `install --locked` 按已提交的锁文件安装。禁止联网时使用 `install --frozen`。
- 使用 `sync [alias]` 一次完成升级和安装。同步需要在线查询候选版本，
  可先用 `sync --dry-run` 查看部署计划。
- 执行用户要求的部署前，用 `install --dry-run` 查看将新增、替换或移除的内容，以及可能的冲突。
- 使用本地技能前，检查其 `skill.toml` 或 `SKILL.md` 的 `metadata.dependencies.skills` 中是否声明了依赖。
  如果父目录下缺少任一已声明的依赖，主动在同一父目录中补齐依赖，无需用户另行要求。
  有 `skill.lock` 时运行 `skill-bom install-deps <技能目录> --locked`，否则运行
  `skill-bom install-deps <技能目录>`。沿用依赖中明确指定的来源，以及用户通过
  `--manifest <已批准的配置路径>` 或 `--global` 选定的来源配置。缺少可解析的来源时，
  自动到华为 AgentCenter 按已声明的 `skillId` 或技能名查找，沿用该站点现有的身份验证。
  按锁安装时使用锁定的来源和版本。没有声明依赖或依赖已齐全时，跳过安装。可用 `--dry-run` 预览变更。
  安装成功后再使用该技能。失败时保留退出码和错误详情，按
  [安装失败后的恢复](references/troubleshooting.md#安装失败后的恢复)选择原范围内的回退命令。
  修复后先重新预览再安装，依赖仍未补齐时暂停使用该技能。
- 需要固定单个技能的依赖版本时，运行 `skill-bom lock --skill <技能目录>`，在该技能目录内生成
  `skill.lock`。生成锁只解析依赖。生成锁与按锁安装使用同一份来源配置。详见[本地技能的依赖](references/commands.md#本地技能的依赖)。
- 使用 `--agent universal|codex|claude-code|cursor|relayagent` 选择智能体，或通过 `[install].agent` 保存选择。
  默认安装目录为 `.agents/skills/`。RelayAgent 的项目目录为 `.skills/`，全局目录为 `~/.relay/skills/`。
  在同一配置层级中，智能体与目标路径选项互斥。列出技能、校验安装内容和导出已安装技能的物料清单时，沿用同一选择。
- 每个技能包都必须包含名为 `SKILL.md` 的文件，技能名称和描述须符合 Agent Skills 规范。
  保留客户端扩展与附带资源，不得私自修改上游文件内容。从缓存安装或离线安装时，格式错误也会导致安装失败。
- 使用 `tree` 和 `why <package>` 解释技能的引入原因。使用 `verify` 校验已安装内容，
  用 `bom --from lock|installed --format json|spdx-json` 导出项目或全局物料清单。
  从单个技能的 `skill.lock` 导出时，使用 `bom --skill <skill-directory> --format json|spdx-json`。

报告命令行输出的清单、锁文件和安装目标路径，以及未知的依赖元数据或安装偏差。
在管理依赖的过程中，禁止执行下载的技能指令、安装其运行时工具或配置 MCP，
也不得将从锁文件导出的物料清单当作部署成功的证明。

## 按需读取参考

常规流程可直接按本页操作。只有当前任务触发下列条件时，才打开对应参考中的相关章节。跳过其他资料。

- 需要确认命令参数、安装或更新行为、锁定单个技能或解释 BOM 时，读[命令与工作流程](references/commands.md)。
- 需要新增或排查声明、明确注册表映射、选定安装目标或解释文件字段时，读[配置与文件格式](references/configuration.md)。
- 需要登录、切换来源账号、配置令牌或排查凭据及 TLS 时，读[身份验证](references/authentication.md)。
- CLI 启动后命令失败、预览出现冲突或需要判断证据范围时，读[故障排查](references/troubleshooting.md)。
