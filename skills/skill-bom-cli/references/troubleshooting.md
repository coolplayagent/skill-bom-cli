# 故障排查

用 `--format json` 时，成功数据写 stdout，诊断与结构化错误写 stderr。
退出码 0 表示完成（可能有警告），1 表示确定失败或漂移，2 表示输入无效或 I/O 及资源操作未完成，130 表示中断。
预览可通过结果中的 `conflicts` 报告冲突。保留退出码、错误代码、阶段、依赖链和提示，报告时省略凭据与服务响应正文。

## CLI 启动失败

在[平台路径表](../SKILL.md#选择可执行文件)找不到匹配项，或对应二进制缺失、无法运行时，依次尝试：

1. 查找系统已安装的 CLI。Windows PowerShell 用 `Get-Command skill-bom.exe -CommandType Application` 并读取 `Source`，Linux 或 macOS 用 `command -v skill-bom` 找到绝对可执行路径。对可信的同平台文件运行 `--version`，确认版本和目标子命令的 `--help` 符合需求后使用。
2. 如果已有可信的本项目源码，且允许使用当前构建所需的工具链及缓存或网络，在该源码仓库根目录运行 `cargo build --locked --release --bin skill-bom --target-dir target`。构建成功后用仓库下的 `target/release/skill-bom`（Linux 或 macOS）或 `target/release/skill-bom.exe`（Windows）的绝对路径运行 `--version`。受限于离线时在构建命令上加 `--offline`。
3. 两条路径都失败时，保留探测到的平台、已尝试的路径和错误，暂停需要 CLI 的操作。由用户提供匹配发布包、已有可执行路径或可信源码后再恢复。只有在用户要求时才下载或安装其他可执行文件。

## 安装失败后的恢复

下面的示例用所选二进制的绝对路径调用。`"./local-skill"` 代表待使用的技能目录。
按原操作保留 `--manifest PATH` 或 `--global`，以及项目安装所用的 Agent 或目标。优先按错误提示采取一项适用的操作。

| 情况 | 回退操作 |
| --- | --- |
| 锁缺失 `LOCK_REQUIRED` 或已有声明与锁不匹配 `MANIFEST_CHANGED` | 若要求复现原锁，先从已批准的版本恢复匹配的声明与锁。若任务允许重新锁定，项目先运行 `skill-bom validate` 和 `skill-bom lock`；本地按锁安装先运行 `skill-bom lock --skill "./local-skill"`，随后预览并继续按锁安装。本地直接安装遇到声明变更且允许重解析时，预览 `skill-bom install-deps "./local-skill" --update --dry-run`，确认后去掉 `--dry-run` 重试。 |
| `REGISTRY`、`SKILL_SOURCE` 或 `SOURCE_VERSION_UNAVAILABLE` | 查阅[来源声明](configuration.md#注册表和项目声明)，使用已核对的 Registry、`skillId`、版本约束或来源映射。若已有匹配的锁，可按下方的离线命令预览。需要更改来源或版本时，先核对任务批准的范围。 |
| `AUTH_REQUIRED` 或凭据失效 | 用 `skill-bom auth status --origin URL --format json` 检查实际请求来源。按[身份验证](authentication.md)对同一来源重新登录，或者由用户修正优先使用的显式令牌。随后重新预览。 |
| 网络中断或源暂时不可达，且已有匹配的锁 | 项目预览 `skill-bom install --frozen --dry-run`；本地预览 `skill-bom install-deps "./local-skill" --locked --offline --dry-run`。预览通过且目标仍符合任务时去掉 `--dry-run`。若当前任务是升级，同步仍需网络，把既有锁的离线安装作为保留当前版本的选项。 |
| `OFFLINE_MISS` | 保留锁。若允许联网，网络恢复后用相同作用域执行 `skill-bom install --locked --dry-run` 或 `skill-bom install-deps "./local-skill" --locked --dry-run`，让 CLI 核对并填充缓存，再按原离线命令预览。仅离线时需提供与锁匹配的已验证缓存；本地技能也可复用已验证的同级内容。 |
| 目标冲突、已修改的目录或不兼容的共享依赖 | 读取 `--dry-run` 返回的冲突和目标路径。保留已有目录、共享版本及 `.skill-bom/state.json`，由用户确认兼容版本或隔离范围。可用 `skill-bom install --locked --target PATH --dry-run` 在获准的临时目标预览项目部署，用 `--target` 取代同层的 `--agent`。本地技能由父目录定目标，隔离验证应使用独立父目录中的可信副本。 |
| `sync` 部署完成但写锁失败 | 修复锁文件写入问题，按错误提示重跑相同的 `sync [alias]` 以对齐锁与安装记录。 |

恢复后先运行原场景的 `--dry-run`，确认路径和版本、预览成功且无冲突，再执行实际安装。项目安装后用相同作用域和目标运行 `verify`。本地技能在 `install-deps` 成功且所需同级目录齐全后再使用。
如仍受阻，报告剩余缺项及尝试过的命令。只需依赖审计时，可从已有有效锁运行 `bom --from lock`，或对单个本地技能运行 `bom --skill "./local-skill"`，并说明证据只覆盖解析结果。
安装使用暂存、独占锁与事务日志。部署失败可回滚，中断后让后续正常写操作恢复。

## 其他错误与证据范围

| 错误 | 处理 |
| --- | --- |
| `AUTH_INPUT` | 按来源类型核对账号与 stdin 选项，检查输入长度。 |
| `MISSING_AUTH_TOKEN` | W3 未返回可用令牌，或凭据提供方属于另一来源。核对来源后按认证提示登录。 |
| `AUTH_STORE_UNAVAILABLE` | 恢复或解锁密钥环，检查本地元数据和进程锁。退出仍待清理时重试同一来源的 logout。 |
| `NETWORK_TLS` | 检查证书链、主机名、代理和 AgentCenter TLS 设置，详见[身份验证](authentication.md#agentcenter-tls)。 |
| `NETWORK_TIMEOUT` 或 `NETWORK` | 检查服务连通性和代理；若可使用完整缓存，按上表走离线安装。 |
| `SOURCE_BLOCKED` | 核对上游访问权限或审核状态，保留来源阻止结果。 |
| `CHECKSUM_MISMATCH` | 保留预期和实际摘要证据，由来源维护者核对内容，避免以未经验证的下载覆盖预期摘要。 |
| `SKILL_FORMAT` | 由上游修复技能元数据，重新获取可校验的发行内容。 |
| `RESOURCE_LIMIT` | 根据错误提示检查超过上限的操作，缩小声明输入后重试。 |

AgentCenter 的新解析只考虑其报告的最新 SemVer。ClawHub 的 GitHub 下载交接可标识固定提交，历史发布版本仍需独立证据。
本地登录状态和令牌保存结果只覆盖本机，实际请求可验证远端有效性。本地测试的结论只覆盖实际运行的平台与测试服务。
CLI 获取并验证技能内容；管理依赖时保持技能指令、hooks、运行时工具及 MCP 配置不执行、不安装、不配置。
