# 按来源管理登录账号

每个来源（origin）保存一个账号。登录替换当前来源的账号，退出只移除该来源的会话。
来源由协议、主机和端口组成，不包含账号、路径、查询或片段。默认 HTTPS 443 端口和末尾斜杠会被归一化，不同端口各自管理。
远程来源要求 HTTPS，本地测试可使用回环 HTTP。ClawHub 注册表的不同基础路径共用同一来源的凭据。
登录、状态和退出都可脱离项目声明运行，省略 `--origin` 时选择 `https://agent.huawei.com`。

## 官方 AgentCenter 的 W3 登录

```sh
skill-bom auth login --origin https://agent.huawei.com --username your-account
skill-bom auth status --origin https://agent.huawei.com --format json
```

交互式密码输入会隐藏。非交互登录须同时传入 `--username NAME --password-stdin`，用安全输入源通过标准输入提供密码。此来源不接收 `--token-stdin`，也没有直接传递密码的参数或环境变量。
密码只发送到固定的华为 secureLogin HTTPS 端点。登录和 AgentCenter 请求拒绝重定向；密码和令牌分别保存到系统密钥环。旧版的 skill-bom W3 登录记录在升级后仍可读取。

服务端提供有效期时采用服务端时间，否则使用本地四小时有效期。会话过半后可自动刷新，认定为认证拒绝的详情或下载请求最多刷新并重试一次。
刷新失败按提示重新登录。登录失败保留已有账号。显式环境变量令牌不会刷新。W3 登录需要联网。

## 其他注册表的令牌登录

```sh
skill-bom auth login --origin https://clawhub.ai --username your-account
skill-bom auth login --origin https://registry.example --username service-account --token-stdin
skill-bom auth status --all --format json
skill-bom auth logout --origin https://clawhub.ai
```

第一条命令隐藏输入令牌。第二条命令需要从安全输入源向 stdin 提供令牌。
`--username` 为本地账号标签。保存令牌可离线执行，成功只表示凭据已保存在本机。令牌的远端有效性和过期时间未知，拒绝后从该服务取得新令牌并对同一来源重新登录。
非交互输入须同时提供 `--username` 和对应 stdin 选项，`--password-stdin` 和 `--token-stdin` 互斥。
账号、密码和令牌输入上限分别为 256、4096 和 16384 字节。stdin 只去掉行末换行。令牌须为可打印 ASCII 且包含非空白内容。
密码和令牌值只经隐藏输入或安全 stdin 来源提供，避免进入命令参数、对话、声明、锁和 BOM。

## 凭据选择、状态和存储

AgentCenter 使用 `X-Auth-Token`，ClawHub 使用 Bearer。先用注册表配置中非空的 `token_env`，否则读取当前来源已保存的凭据。
显式令牌被拒后，修正同一环境变量再重试。ClawHub 无凭据时仍可访问公共资源，AgentCenter 需要有效凭据。
GitHub 下载交接及跨来源跳转不会收到原始注册表凭据；Git 和普通 HTTPS 归档独立认证。
遇到 `AUTH_REQUIRED` 时从当前声明确认注册表来源，先检查该来源的 `auth status --origin URL`。缺少有效凭据时，由用户对该来源登录或提供获准的令牌配置，再沿用原声明重跑预览。密码选项只接收该来源所需的密码，禁止将环境中的其他凭据用作登录输入或替换原来源。

`auth status` 仅读本地元数据，返回来源、登录方式（`w3` 或 `token`）、账号、过期信息和待清理状态。它无需访问网络或密钥环。
令牌会话的 `expires_at`、`expiry_source` 和 `expired` 为 null。`--all` 返回按来源排序的 `sessions`，包括已保存账号和待清理记录。
`logged_in` 表示存在本地记录，远端有效性须通过实际服务请求确认。

凭据保存在 Windows Credential Manager、macOS Keychain 或 Linux Secret Service。元数据文件只保存凭据引用。配置根和来源隔离。
密钥环不可用会明确失败，恢复密钥环后重试。退出先撤销会话再清理密钥环，失败的清理可对同一来源再次执行 `auth logout --origin URL`。环境变量令牌不受退出影响。

## AgentCenter TLS

`AGENTCENTER_VERIFY_TLS` 同时控制 W3 和所有 AgentCenter 注册表（含自定义地址）的 HTTPS 请求，默认 `false` 用于兼容内网证书链。
`false` 会关闭证书和主机名校验，只有在信任的内网内使用。可设置 `true` 强制验证，校验失败后不会自动降级。
Linux 和 macOS 可运行 `export AGENTCENTER_VERIFY_TLS=true`，Windows PowerShell 可运行 `$env:AGENTCENTER_VERIFY_TLS = "true"`，再在同一 shell 运行相关 CLI 命令。
还接受 `1/0`、`yes/no`、`on/off`，忽略大小写和首尾空白；空值和非法值会返回 `CONFIG`。
严格模式使用 rustls 的标准信任根。若内网证书链不受信，先由服务维护者修复证书链。ClawHub、普通 HTTPS 归档以及 Git 的 TLS 设置不受此变量影响。
连接问题见[故障排查](troubleshooting.md)。
