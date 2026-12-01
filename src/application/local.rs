//! Resolve a local Skill declaration and install only its sibling dependencies.
use super::{report_warnings, strict};
use crate::domain::*;
use crate::installer::{self, local};
use crate::interfaces::{Cli, Output};
use crate::{config, env, paths, resolver::Resolver, sources::Provider, store};
use std::collections::BTreeSet;
use std::path::Path;

pub(super) fn install(cli: &Cli, directory: &Path, dry_run: bool, update: bool) -> Result<Output> {
    if cli.target.is_some() || cli.agent.is_some() {
        return Err(Error::new(
            "SCOPE",
            "install-deps derives its target from the local Skill directory",
            2,
        ));
    }
    let directory = paths::absolute(directory)?;
    let target = directory
        .parent()
        .ok_or_else(|| Error::new("PATH", "A Skill directory must have a parent", 2))?;
    let skill = store::skill(&directory)?;
    let basename = directory
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| Error::new("PATH", "Skill directory name must be UTF-8", 2))?;
    skill.matches_directory(basename)?;

    let dirs = env::directories()?;
    let config_path = if cli.global {
        Some(dirs.config_dir().join("skills.toml"))
    } else {
        cli.manifest.as_deref().map(paths::absolute).transpose()?
    };
    let mut manifest = match &config_path {
        Some(path) => config::read_manifest(path)?,
        None => config::Manifest::parse("schema_version = 1\n[project]\nname = 'local-skill'")?,
    };
    manifest.project.name = "local-skill".into();
    manifest.install = config::Install::default();

    let package_path = directory.join("skill.toml");
    let package = match std::fs::symlink_metadata(&package_path) {
        Ok(_) => Some(config::package::parse(
            &paths::read(&package_path, 1024 * 1024)?,
            &skill,
        )?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let declaration = package.as_ref().map(|p| &p.declaration);
    manifest.dependencies = manifest
        .skill_dependencies(&skill, declaration)
        .map_err(|e| {
            if matches!(e.code.as_str(), "REGISTRY" | "SKILL_SOURCE") {
                let hint = format!(
                    "{} Select the source configuration with --manifest PATH or --global.",
                    e.hint
                );
                return e.hint(hint.trim());
            }
            e
        })?
        .ok_or_else(|| {
            Error::new(
                "LOCAL_DECLARATION",
                "Local Skill has no dependency declaration",
                2,
            )
            .hint("Declare dependencies in skill.toml or SKILL.md metadata.dependencies.skills.")
        })?;
    let declaration_digest = json_digest(&(
        manifest.digest()?,
        &skill.name,
        declaration,
        package.as_ref().map(|p| &p.version),
    ))?;
    let mut previous = installer::read(target, local::OWNER)?;
    let mut guard = None;
    if !dry_run && (previous.is_some() || local::pending(target)) {
        guard = Some(installer::acquire(target, local::OWNER)?);
        previous = installer::read(target, local::OWNER)?;
    }
    let mut provider = Provider::new(
        &manifest,
        dirs.cache_dir().join("content-v1"),
        cli.offline,
        cli.strict_metadata,
    )?;
    let pinned = previous
        .as_ref()
        .map(|state| local::root_lock(state, &skill.name))
        .transpose()?
        .flatten();
    let lock = if let Some(pinned) = pinned
        && !update
    {
        if pinned.manifest_digest != declaration_digest {
            return Err(Error::new(
                "MANIFEST_CHANGED",
                "Local Skill dependency declaration changed",
                1,
            )
            .hint("Run install-deps --update to resolve the edited declaration."));
        }
        pinned
    } else {
        let mut lock = Resolver::new(
            &manifest,
            &mut provider,
            previous.as_ref().map(|s| &s.lock),
            BTreeSet::new(),
        )
        .resolve()?;
        lock.manifest_digest = declaration_digest;
        lock
    };
    if cli.strict_metadata {
        strict(&lock)?;
    }
    report_warnings(&lock, cli.offline);
    let prepared = local::prepare(target, &skill.name, &lock, previous.as_ref())?;
    let additions: BTreeSet<_> = prepared
        .plan
        .changes
        .iter()
        .map(|change| change.package.as_str())
        .collect();
    for (id, p) in &lock.packages {
        if additions.contains(id.as_str()) {
            provider.ensure(p)?;
        }
    }
    let plan = if !dry_run && prepared.needs_commit() {
        let guard = match guard {
            Some(guard) => guard,
            None => {
                let guard = installer::acquire(target, local::OWNER)?;
                if installer::read(target, local::OWNER)?.is_some() {
                    return Err(Error::new(
                        "TARGET_CHANGED",
                        "Installation changed during resolution",
                        2,
                    )
                    .hint("Retry install-deps against the new installation state."));
                }
                guard
            }
        };
        prepared.deploy(target, &provider.store, &guard)?
    } else {
        prepared.plan
    };
    let additions: BTreeSet<_> = plan.changes.iter().map(|c| c.package.as_str()).collect();
    let packages: Vec<_> = lock
        .packages
        .iter()
        .map(|(id, p)| {
            serde_json::json!({
                "package": id,
                "directory": p.directory,
                "version": p.candidate.version,
                "revision": p.candidate.revision,
            "action": if !plan.conflicts.is_empty() {
                    "blocked"
                } else if additions.contains(id.as_str()) {
                    "add"
                } else {
                    "reuse"
                },
            })
        })
        .collect();
    let mut output = Output::json(serde_json::json!({
        "skill": skill.name,
        "skill_directory": directory,
        "target": target,
        "dry_run": dry_run,
        "declaration": {
            "skill_md": directory.join("SKILL.md"),
            "skill_toml": declaration.map(|_| &package_path),
            "source_config": config_path,
            "dependencies": manifest.dependencies,
            "digest": lock.manifest_digest,
        },
        "packages": packages,
        "changes": plan.changes,
        "conflicts": plan.conflicts,
    }))?;
    output.exit_code = u8::from(!plan.conflicts.is_empty());
    Ok(output)
}
