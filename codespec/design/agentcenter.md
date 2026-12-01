# AgentCenter Registry adapter (Issue #2)

This extension implements the [Issue #2](https://github.com/coolplayagent/skill-bom-cli/issues/2)
request using the behavior reported there. The RelayAgent source, a formal
AgentCenter API Schema, credentials and a live service were unavailable in this
repository. Local contract tests exercise the reported shapes; they do not
establish that the internal service currently serves those shapes. The
[test contract](../test/skill-bom-cli.md) keeps that gap explicit.

## Declaration and identity

`[registries.alias]` accepts `kind = "agentcenter"`, a credential-free HTTPS
base URL and optional `token_env`. A nonempty named environment variable supplies
the authoritative W3 `X-Auth-Token`; otherwise the trusted origin uses skill-bom's
own [W3 login](w3-auth.md). Secrets are never serialized in declarations or locks. Each dependency uses the
Registry alias, a stable `skillId` in `package`, and a SemVer `version` request.
`tag` and `rev` are unsupported. An optional explicit `subdir` selects the ZIP
package root. By default the archive root is used. If the archive contains only
one top-level directory, that directory can provide the exact `SKILL.md`
entrypoint. Root selection examines at most one level when `subdir` is absent.
Deployment uses the validated Skill name. The `PackageId` is the Registry URL,
skillId and configured subdirectory, independently of display name or alias.

```toml
[registries.market]
kind = "agentcenter"
url = "https://agent.huawei.com"
token_env = "AGENTCENTER_W3_TOKEN"

[dependencies.review]
registry = "market"
package = "review-skill-id"
version = "=1.2.3"
# subdir = "package/root"  # select a Skill root within a more complex archive
```

The Registry detail endpoint returns only `latestVersion` in the reported
contract. Consequently, a fresh resolution exposes **only that one SemVer
candidate**, even for a range. If it does not satisfy the request, resolution
fails; the adapter does not invent a version catalog or silently install a
different release. Fresh locking of a historical release is rejected until a
version-specific detail/inventory contract is available. An existing lock can
re-fetch its older version using the download API and accepts it only when the
archive SHA-256 still matches the lock. Existing verified cache works offline.

## HTTP and content contract

The adapter calls `GET /mcpService/external/skills/v1/get?skillId=...` and
`POST /mcpService/external/skills/v1/download` with JSON `{skillId,version}`.
The detail response must contain a successful `code` (0, 200 or 20000) or
`success: true`, an object `data`, the exact requested `skillId` and a valid
SemVer `latestVersion` (or `version`). Numeric/string business codes are
accepted. HTTP 400/401/403, empty/null responses and business 40100/40300 signal `AUTH_REQUIRED`;
automatic credentials allow one refresh and read replay, while explicit tokens do not refresh;
there is no fallback to Git. Non-JSON errors are reported by HTTP status,
without echoing response bodies. Requests have bounded retries, timeouts and
response sizes. AgentCenter authenticated requests reject redirects. Following
[Issue #4](https://github.com/coolplayagent/skill-bom-cli/issues/4),
`AGENTCENTER_VERIFY_TLS` defaults to false for W3 login and AgentCenter detail /
download requests, including custom registries. Explicit true enforces certificate
and hostname verification with no fallback. Other HTTPS source requests retain
strict verification. See [W3 TLS policy](w3-auth.md#tls-compatibility) for risks
and parsing/error contracts. Credentials are not sent to any other origin.

The download must be ZIP bytes with ZIP or octet-stream content type. Shared
archive extraction rejects traversal, links, duplicate paths, case collisions
and resource-limit breaches. The content-addressed store records the archive
SHA-256 and the independent `skill-tree-sha256-v1` inventory, rechecking both
on cache repair and deployment. `skill.toml`, if present, must agree with the
selected version and can declare transitive Skill dependencies. Without it,
dependency metadata stays unknown unless the root supplies an exact supplement;
`--strict-metadata` applies unchanged. No upstream signature or per-file digest
is claimed because the reported AgentCenter contract does not supply one.

Unlike RelayAgent's reported list/search flow, this CLI requires an explicit
skillId and uses direct detail lookup. It does not need the name-deduplicating
`POST .../skills/v2/query` endpoint, whose list does not provide a complete
version catalog. This avoids merging distinct skillIds and keeps package
identity stable.

The adapter is a separate `//src/sources:agentcenter` `rust_library` alongside
other sources. `net` owns GET/POST transport and auth-header confinement;
`sources/agentcenter.rs` owns protocol, identity and ZIP acquisition;
`store` and `installer` retain content verification and transaction ownership.
This is a Registry source, not an Agent-specific installation adapter. The
[Agent discovery presets](agent-skills.md) are selected independently of this source.
