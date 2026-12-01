# Skill BOM CLI requirements

This document implements the intent of
[Issue 1](https://github.com/coolplayagent/skill-bom-cli/issues/1).
The normative scope is Skill acquisition, dependency resolution, independent
project/global installation, verification and BOM export. Runtime tool installation,
MCP configuration, registry publishing and Agent runtime integration are excluded.
Agent discovery-directory presets and standard Skill validation are included.
See [design](../design/skill-bom-cli.md), [AgentCenter extension](../design/agentcenter.md)
and [test evidence](../test/skill-bom-cli.md).

| ID | Requirement and acceptance condition |
| --- | --- |
| R01 | Strict versioned TOML; explicit sources; unknown fields include parser position; no credentials in locks. Project-relative paths and CLI overrides are distinct. |
| R02 | Read package identity and dependencies from skill.toml or SKILL.md. The package version may come from SKILL.md metadata.version and is optional for YAML-only declarations. Require valid SemVer, agreement between provided fields and agreement with versioned candidates. SKILL.md metadata.dependencies.skills can independently declare dependencies using explicit root Registry mappings. YAML dependency names must match the resolved SKILL.md names. A nonempty TOML dependency table must agree with the YAML list if both are present. Comparator order does not affect agreement. String-valued metadata.dependencies remains ordinary metadata. Existing entrypoints remain byte-identical. Missing metadata remains unknown. Exact-source user supplements cannot override upstream declarations. Strict mode refuses incomplete metadata. |
| R03 | Single version per source identity; Rust SemVer semantics, highest compatible versions, deterministic backtracking, lock preference, targeted updates, complete conflict chains, cycle and resource errors. Revision identities never satisfy SemVer. |
| R04 | Git HTTPS/SSH, configurable tags, subdirectories and full-commit locks. Moving tags cannot replace locked bytes. No hooks, recursive submodules, or unmaterialized LFS content. |
| R05 | SHA-256-pinned HTTPS ZIP/tar.gz with explicit package root. Reject traversal, links, devices, duplicate files, case collisions and bounded-resource violations. |
| R06 | Owner-qualified ClawHub identity, bounded complete pagination, ZIP and fixed GitHub handoff, per-file/upstream hashes, historical-version proof, rate limits, text errors, protocol errors and scan observations. No blocked-source bypass. |
| R07 | Matching locks and verified immutable cache yield identical bytes. Changed remote content and corrupt cache never silently succeed. |
| R08 | Acquire all content before deployment; target lock, same-filesystem staging, backup/journal, rollback and next-writer crash recovery. Preserve local modifications and unmanaged paths. |
| R09 | Independent OS-standard global and project scope, explicit target ownership, safe installation names, separate deployment-name conflict errors. |
| R10 | Offline prohibits HTTP/Git access. Complete cache works; absent/corrupt cache reports failure. Frozen means locked plus offline. |
| R11 | Explicit lock/installed BOM views, complete graph and evidence scopes, unknown metadata, user supplements, drift diagnostics, deterministic UTC timestamps, no secrets or absolute target paths. `bom --skill` exports the graph from a local Skill's `skill.lock` as native JSON or SPDX JSON offline, using the Skill name as the root. The SPDX namespace distinguishes root names with the same lock and timestamp. |
| R12 | SPDX 2.3 official Schema, unique identifiers/references, root DESCRIBES and DEPENDS_ON edges, no invented PURL, filesAnalyzed false, archive/tree checksum distinction and NOASSERTION for unknown licensing. |
| R13 | Pinned Cargo/Bazel graph and toolchains; independent unit/integration gates, >=90% Rust line coverage, Miri/ASan, architecture and file budgets, Linux/macOS/Windows CI and truthful final Qualitygate evidence. |
| R14 | Archive, Git and ClawHub source adapters and source orchestration are separate Bazel `rust_library` compilation units with Cargo API parity; a version-matched CLI Skill with offline references plus platform binaries forms one verified release archive, and a navigable book documents use, formats, architecture and verification. |
| R15 | An explicit AgentCenter Registry uses stable skillId identity, origin-bound X-Auth-Token, direct detail and versioned ZIP download, validated response and archive bytes, independent archive/tree hashes, existing cache and install transactions, and a separate Bazel library. Without `subdir`, accept an exact entrypoint at the archive root or inside its sole top-level directory. Fresh resolution offers only the reported latest SemVer; unavailable historical versions fail closed. |
| R16 | `sync [alias]` upgrades using update's root selection, verifies all resolved content before deployment, and writes the lock only after successful installation. Preview reports changes and conflicts without changing lock or target; offline sync fails explicitly. A post-deployment lock-write failure reports the reconciliation command. |
| R17 | W3 auth login/status/logout work before manifest loading with text/JSON output. Hidden interactive or bounded stdin passwords, fixed HTTPS secureLogin, official OS credential stores, isolated per-origin single-account state with compatible legacy W3 metadata and token login for other origins, explicit-token precedence, trusted-origin confinement, optional ClawHub credentials, origin-specific status/logout and sorted status --all, declared expiry/default four-hour half-life policy, one refresh/replay per rejected read, bounded cross-process lock and logout tombstones. Validation, cache hits and offline operations never acquire credentials. Failures redact secrets and never claim successful cleanup. See [W3 design](../design/w3-auth.md). |
| R18 | Issue #4: AGENTCENTER_VERIFY_TLS defaults to false for W3 login/refresh and AgentCenter detail/download; explicit true enforces certificate/hostname verification without downgrade. Parse booleans strictly; other sources retain verification, fixed destinations and redirect rules remain intact. Report sanitized TLS, timeout and other network failures distinctly. Document internal-chain risks and verify with isolated HTTPS fixtures. |
| R19 | Require exact SKILL.md and bounded data-only YAML parsing for Agent Skills standard fields, Unicode/NFKC portable names, required description and name/directory agreement. Preserve client extension value types, including under `metadata`, and all resource bytes. Check fresh, cached, locked and offline deployment; structured metadata and supplements cannot bypass format or rename skills. Historical records remain auditable and unchanged legacy content can be upgraded. |
| R20 | Support universal, codex, claude-code, cursor and relayagent through --agent and install.agent. Select one target with CLI-over-manifest precedence and same-layer target/agent exclusion. Default to project/user .agents/skills; RelayAgent uses project .skills and user ~/.relay/skills. Persist init selection, retain explicit old targets without migration, isolate Agent home under SKILL_BOM_HOME, report resolved targets and distinguish filesystem contracts from real client evidence. |
| R21 | Install the direct and transitive dependencies of an existing local Skill into its parent directory. Respect explicitly selected sources and use Huawei AgentCenter for dependencies without a source or mapping. Resolve by declared `skillId` or dependency name. Allow undefined Registry aliases with a valid `skillId` and SemVer constraint to use the default. Preserve local roots and unrelated siblings, pin each declaration in the shared target transaction record, and report preview, reuse and conflicts. Resolve a standalone `skill.lock` independently of the target with `lock --skill`. With `install-deps --locked`, require a matching lock and verify exact pins without candidate queries. Both modes can reuse verified shared dependencies with an empty cache and restore completely missing directories for the current Skill. Preserve the previous installation on shared conflicts and reject partially deleted or modified package contents. |

Required CLI commands are init, validate, lock, update [alias], sync [alias], install, install-deps, tree,
why, list, verify, bom and auth login/status/logout. Install supports locked/frozen/dry-run; common options
select manifest, global scope, Agent preset or target, offline access, JSON output and strict
metadata. `schema` additionally exports implementation-generated JSON Schemas.

Exit 1 denotes a definite conflict, content mismatch or drift; exit 2 denotes
invalid input or an incomplete I/O/resource operation. Interruptions use 130.
Successful output may include explicit non-blocking unknown/suspicious warnings.
Acceptance requires exercised evidence, not merely presence of an implementation
or test definition. Live service and non-host platform runs remain separately
identified until actually executed.
