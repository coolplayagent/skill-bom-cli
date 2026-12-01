# Commands and workflows

Run the matching bundled executable described in [SKILL.md](../SKILL.md).
Use `--help` on the executable or a subcommand for accepted arguments.

| Command | Purpose |
| --- | --- |
| `init` | Create a minimal skills.toml without overwriting a file |
| `validate` | Check declarations; no credential lookup or service validation |
| `lock [--skill <skill-directory>]` | Resolve and lock a project's or local Skill's dependencies |
| `update [alias]` | Upgrade all roots or one declared root alias |
| `sync [alias] [--dry-run]` | Upgrade, verify and deploy; write the lock after deployment |
| `install [--locked] [--frozen] [--dry-run]` | Install verified content, retaining locked versions |
| `install-deps <skill-directory> [--dry-run] [--locked\|--update]` | Install the dependencies of a local Skill as siblings |
| `tree` / `why <package>` | Explain the dependency graph and introduction paths |
| `list` / `verify` | Inspect installation records and detect content drift |
| `bom --from lock\|installed` | Export a project or global BOM |
| `bom --skill <skill-directory>` | Export a local Skill's locked BOM |
| `schema manifest\|package\|lock\|bom\|installed\|error` | Export a versioned JSON Schema |
| `auth login/status/logout` | Manage local [origin accounts](authentication.md) |

Global flags include `--manifest PATH`, `--global`, `--target PATH`,
`--agent universal|codex|claude-code|cursor|relayagent`, `--offline`,
`--strict-metadata`, and `--format text|json`. `--format spdx-json` is BOM-only.

## First installation

Read or create the [declaration](configuration.md), then run:

```sh
skill-bom validate
skill-bom lock
skill-bom install --locked --dry-run
skill-bom install --locked
skill-bom verify
```

Review the printed manifest, lock and target paths. Preserve the selected Agent
or target for subsequent list, verify and installed BOM commands. `--locked`
requires a matching lock. `--frozen` additionally prohibits network access and
requires complete verified cached content.

## Dependencies of a local Skill

```sh
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml --dry-run
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml
skill-bom lock --skill "./local skills/codehub-mr-review" --manifest skills.toml
skill-bom install-deps "./local skills/codehub-mr-review" --manifest skills.toml --locked
```

Match the local directory name to the `SKILL.md` name. Use `--manifest` or
`--global` to select configured Registry aliases and name mappings. Explicit
sources take precedence. Without a source or a mapping, the commands use
Huawei AgentCenter and use the declared `package` as the `skillId`, or the
dependency name if `package` is absent. An undefined Registry alias can use
the same default when it supplies a stable `skillId` and a SemVer constraint.
The local declaration supplies all root dependencies. Its parent directory
is the target. Preview prints the target, declaration, packages and conflicts.
Preview can fill the content cache.

The sibling directory's `.skill-bom/state.json` records successful installs,
including empty declarations. Direct installation uses the local declaration
and the target record. Repeat installation reuses those pins. Pass
`--update` after declaration edits to resolve new dependencies or replace
a pin that other local Skills and packages outside the new dependency graph
no longer use. Resolution tries versions compatible with shared pins and
managed sibling directories. Unsatisfiable shared
pins, unmanaged name collisions and directories owned by a project require
conflict resolution.

`lock --skill` resolves the full graph independently of the target and
writes `skill.lock` in the Skill directory. Use the same source configuration
with `install-deps --locked` to verify and deploy those exact pins. A
missing or stale lock requires regeneration. A shared dependency with
incompatible pins blocks installation and preserves the target record.
Both modes update the same target record after successful installation.
`--locked` supports `--dry-run` and `--offline` and conflicts with `--update`.
Both modes can reuse verified installed dependencies even with an empty cache.
Both restore completely missing managed directories required by the current
Skill. Offline restoration requires verified cached content. Modified or
partially deleted directories still cause a conflict.

## Upgrade and audit

Use `sync [alias] --dry-run` to preview an explicitly requested upgrade, followed
by `sync [alias]`. Preview may populate cache but changes neither lock nor target.
Sync queries candidates online; it cannot run offline. A failure writing the lock
after successful deployment provides a reconciliation command.

```sh
skill-bom bom --from lock --format json
skill-bom bom --from installed --format spdx-json
skill-bom bom --skill ./code-review --format spdx-json
```

With `--skill`, the lock view uses the name from `SKILL.md` and reads the Skill's
`skill.lock`. Both `json` and `spdx-json` work offline before installation.

Lock BOM proves resolution only. Installed BOM checks deployed content. Use
`--timestamp RFC3339` or `SOURCE_DATE_EPOCH` for reproducible BOM timestamps.
Missing upstream dependency metadata remains unknown; use `--strict-metadata`
when incomplete metadata is unacceptable. See [troubleshooting](troubleshooting.md).
