# Verification contract and evidence

See [requirements](../requirements/skill-bom-cli.md) and
[design](../design/skill-bom-cli.md). This matrix identifies executable tests;
it does not predeclare passing results. Actual runs are recorded separately in
`verification/` and the final delivery report.

| Requirement | Rust test target and scenarios |
| --- | --- |
| R01 | config: unknown fields/locations, invalid combinations, credentials, identity, paths; cli: flags, validation and Schema exports |
| R02 | config: legacy metadata, strict mode, supplements, version mismatch, entrypoint ambiguity; skills: TOML and nested version validation, optional YAML-only version, release mismatch, YAML mapping shapes, legacy string metadata and TOML agreement with reordered comparators; resolver: canonical dependency name and TOML alias backtracking; cli: supplement/strict flow, Git revision-only fallback with a transitive dependency and full commit pin, YAML-only direct/transitive deployment via loopback ClawHub, name mismatch during resolution and frozen install, and frozen install with legacy string metadata |
| R03 | resolver: highest/prerelease/backtracking, diamonds, lock preference, targeted update, conflict chains, cycles, bounded graph stress |
| R04 | sources: isolated Git tags/subdir/revisions/moving tags; source failure/security tests |
| R05 | sources: ZIP/tar/gzip, traversal, links, duplicates, case conflicts, size budget, corruption |
| R06 | sources: Rust loopback server and injectable HTTP contract fixtures, ownerHandle, pagination, ZIP file evidence, handoff commit/hash, historical rejection, unknown protocol, rate limits/text errors |
| R07 | sources/cli: retained lock, fixed bytes, cold/hot cache, corruption repair and mismatch rejection; sources: restore an older lock whose TOML and nested frontmatter versions disagree |
| R08 | transactions: faults before/after backup/replace/record, crash simulation and next-writer recovery, contention, unmanaged paths and tampered records |
| R09 | config/cli/transactions: global/project target independence, override and owner conflicts, directory name collision |
| R10 | sources/cli: frozen hot cache, absent/corrupt cache, network request counters |
| R11 | cli/quality: deterministic timestamp and graph, installed view with drift, unknown metadata, no absolute paths. `standalone_lock_pins_transitive_content_without_deploying` checks the local Skill name, complete lock graph, offline export before installation, and deterministic SPDX namespaces that distinguish different Skill names for the same lock and timestamp. `standalone_bom_rejects_invalid_scope_and_missing_or_invalid_locks` checks diagnostics. |
| R12 | cli/quality: pinned official SPDX 2.3 Schema, relationship references, checksum scope and NOASSERTION. The CLI validates SPDX output and direct and transitive relationships for a standalone lock. |
| R13 | quality: architecture DAG, I/O boundaries, authored file budget, docs/examples/Schemas, Cargo/Bazel toolchain alignment; independent CI gates |
| R14 | quality: source Bazel target boundaries, book reachability, mdBook chapter coverage and source links, Skill/Cargo version agreement, deterministic archive contents including all reference bytes, nested resources and valid package-relative links; Bazel builds CLI and Skill package, release workflow checks each native binary; docs-pages builds with pinned mdBook, runs the Rust generated-link checker and deploys main to GitHub Pages |
| R15 | agentcenter: explicit skillId/config, X-Auth-Token GET/POST, identity/business errors, latest SemVer selection, ZIP/content evidence, offline install, historical lock re-fetch and unavailable fresh historical request. `zip_root_selection_is_bounded_and_explicit_subdir_wins` checks flat and wrapped ZIPs, invalid/deeper layouts and explicit overrides. Bazel adapter target and CLI lock/install/verify/BOM. |
| R16 | cli: sync first install, repeat, preview, offline and unknown alias, upgrade, verified deployment and lock/installation agreement, source failure, content mismatch and installation conflict/local modification preservation |
| R21 | skills: `local_dependencies_keep_declared_sources_and_default_to_official_agentcenter` checks source precedence, stable IDs, the official origin and unsupported names. cli: `local_commands_default_to_agentcenter_without_source_configuration` checks default selection for frontmatter, TOML, undefined Registry aliases and an absent global config under offline mode. auth_origins: `default_agentcenter_source_uses_the_official_saved_account` checks the authenticated detail and download protocol with a transport fixture. |
| R21 | cli: local Skill sibling installation from another working directory, direct and transitive archive sources, preview, empty-cache offline reuse, version and directory conflicts, unknown Registry and strict metadata, owned targets and drift. `install_deps_reports_declaration_scope_and_content_errors` checks empty declarations and declaration edits. `standalone_lock_pins_transitive_content_without_deploying` checks stable standalone locks, missing, stale and edited locks, exact archive download with a fresh cache, locked preview, offline installation, and offline restoration and partial-deletion conflicts in both modes. `install_deps_backtracks_around_shared_pins_and_can_update_private_pins` checks Unicode dependency names, independent frontmatter and TOML locks, requests and state for locked conflicts, direct backtracking, and safe replacement of private pins. transactions: `local_restore_recovery_preserves_the_preexisting_absence` checks journal rollback, case-insensitive collision protection and independent restoration of local roots. |
| R17 | auth_origins: independent accounts/replacement/logout, canonical origin scopes, unknown Token expiry/no refresh, corrupt metadata, storage failures, ClawHub/AgentCenter saved-token requests, anonymous ClawHub and explicit precedence; auth: lifecycle, rejected login preservation, storage faults, journals, namespace isolation, explicit overrides, read/write replay and logout fencing; auth_protocol: W3 token/expiry fixtures, AgentCenter refresh, trusted origin, cache/offline zero calls and HTTP auth signals; auth_process: cross-process refresh merging, logout fencing, bounded lock waiting without blocking another origin and process interruption after each secret write; auth_cli: manifest-independent commands, local status, stdin constraints, redaction, unavailable isolated Linux bus; domain/net/interfaces/keyring unit tests: pure expiry including clock overflow, exact secureLogin wire headers/body, redirects, input and official mock backend error mapping |
| R18 | env unit tests: absent/true/false aliases, malformed/empty/non-Unicode values and redaction; net TLS unit tests: self-signed W3/detail/download acceptance, strict rejection without retries, trusted-root success, unchanged ordinary GET verification, redirects/offline, real timeouts and typed sanitized errors; agentcenter CLI: environment-controlled HTTPS detail/ZIP acquisition, invalid settings, strict rejection and archive isolation; auth_cli: invalid TLS setting before network/storage; auth_protocol: transport diagnostics survive login |
| R19 | skills: YAML multiline/quotes/CRLF, strict standard field types and limits, typed metadata extensions and inert interpolation, tags/duplicates/resource exhaustion, exact entrypoint, metadata name agreement, old cache rejection and historical upgrade; sources: reject non-string metadata.version in a downloaded archive without a package or dependency declaration; domain unit tests: Unicode/NFKC names and portable paths; agents: standard-only archive, frozen cache validation, unchanged resources and failure before lock/target mutation |
| R20 | agents: every preset in isolated project/user scope, RelayAgent .skills versus ~/.relay/skills, init persistence, CLI/manifest/custom-path precedence, conflicts, legacy-target preservation, unchanged legacy manifest digest and Claude reserved names; domain unit tests: pure preset paths; quality: exported Schema, bundled Skill validation and test registration |

Agent discovery tests read installed metadata/resources from the documented
directories in temporary environments. They never invoke an Agent or execute
Skill content. RelayAgent paths are a user-confirmed contract. These tests are
not live evidence for Codex, Claude Code, Cursor or RelayAgent. Executed host
platforms and any future real-client smoke runs must be recorded separately.

For R21, the CLI test `installs_wrapped_agentcenter_dependency_beside_local_skill`
checks sibling deployment of a wrapped `wiki-cli` fixture with structured metadata,
including byte preservation and the installation state record.

The AgentCenter fixture is derived from Issue #2's reported contract. Internal
RelayAgent source, a versioned API Schema and live service credentials were not
available here; therefore only the local HTTP fixture is verified. The API's
historical version binding remains unproven, so fresh historical resolution is
rejected. Live smoke requires an authorized service and a disposable test Skill.

W3 fixtures follow Issue #3, including its confirmed HTTPS secureLogin endpoint.
Credential tests use injected memory stores or fixture-only files in temporary
directories; no real Agent login state is read or changed. Keyring mapping unit
tests use keyring-core's mock backend without installing a process-global store.
The Linux CLI failure test points D-Bus at a nonexistent temporary socket.
No actual Windows Credential Manager, macOS Keychain or successful Linux Secret
Service login is claimed by those fixtures. W3/AgentCenter live authentication
requires authorized credentials and is recorded separately if exercised.

Issue #4 TLS regression tests generate ephemeral certificates with rcgen and serve
HTTPS with rustls on loopback. They exercise actual handshakes, not mocked TLS
outcomes. They do not contact Huawei or access a real credential store. The
certificate is trusted only by a test-local client in the verified-success case;
no system trust store is modified. Environment settings are changed only on
isolated child processes. No live W3/AgentCenter TLS success is claimed.

Unit tests (`cargo test --locked --lib --bins --all-features`) and integration
tests (`cargo test --locked --tests --all-features`) are separate entry points.
The full policy lists integration targets explicitly to avoid counting unit tests
twice. Ordinary tests require no public network. Git repositories, HTTP servers,
caches and targets are temporary. Git identity is set per command; user Git
configuration is never changed.

ClawHub contract baseline:
`826992bd72b9f9ab09254dc43551facdf94cb07b`, specifically docs/api.md,
packages/schema/src/schemas.ts, packages/clawhub/src/cli/commands/skills.ts,
packages/clawhub/src/skills.ts and convex/lib/githubHandoff.ts. Fixture shapes
are coded in tests/sources.rs and are deliberately independent of the live
service. The transport mock supplies a fixed GitHub archive; it verifies no token
is sent to GitHub. Live smoke runs are opt-in and report availability gaps.

Bazel exposes //:skill-bom, //:skill-package, //:unit_tests, separate source
adapter libraries and each integration target; all consume
Cargo.lock. Final commands use --lockfile_mode=error. Coverage must meet 90 percent
of Rust lines. Nightly Miri runs only pure domain unit tests; ASan runs native
unit tests with a separate target directory. These are not substituted for stable
testing. Linux host evidence does not establish executed macOS/Windows evidence;
the cross-platform workflow is the execution contract for those hosts.

Resource failures and unexecuted checks are never marked passed. The final full
Qualitygate report preserves snapshot/policy digests, warnings, pending checks
and known limits. Generated lockfiles/Schemas have explicit file-budget exemptions;
authored code/tests/docs/workflows do not.
