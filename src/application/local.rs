//! Resolve, lock, install and audit the dependencies of an existing local Skill.
use super::{bom_output, report_warnings, strict};
use crate::domain::*;
use crate::installer::{self, local};
use crate::interfaces::{BomFrom, Cli, Output};
use crate::resolver::{self, Resolver};
use crate::{
    config, env, paths,
    sources::{self, Provider},
    store,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const LOCK_HINT: &str = "Run lock --skill <skill-directory> using the same source configuration.";

pub(super) enum Action {
    Lock,
    Install {
        dry_run: bool,
        update: bool,
        locked: bool,
    },
}

fn skill_directory(directory: &Path) -> Result<(PathBuf, SkillFrontmatter)> {
    let directory = paths::absolute(directory)?;
    let skill = store::skill(&directory)?;
    let basename = directory
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| Error::new("PATH", "Skill directory name must be UTF-8", 2))?;
    skill.matches_directory(basename)?;
    Ok((directory, skill))
}

pub(super) fn export_bom(
    cli: &Cli,
    directory: &Path,
    from: BomFrom,
    timestamp: Option<&str>,
) -> Result<Output> {
    if !matches!(from, BomFrom::Lock) {
        return Err(Error::new("SCOPE", "bom --skill requires --from lock", 2));
    }
    if cli.manifest.is_some() || cli.global || cli.target.is_some() || cli.agent.is_some() {
        return Err(Error::new(
            "SCOPE",
            "For bom --skill, omit --manifest, --global, --target and --agent",
            2,
        ));
    }
    let (directory, skill) = skill_directory(directory)?;
    let lock = read_skill_lock(&directory.join("skill.lock"))?;
    bom_output(cli, &skill.name, &lock, timestamp, None)
}

pub(super) fn run(cli: &Cli, directory: &Path, action: Action) -> Result<Output> {
    if cli.target.is_some() || cli.agent.is_some() {
        return Err(Error::new(
            "SCOPE",
            "Local Skill commands use the supplied Skill directory instead of --target or --agent",
            2,
        ));
    }
    let (directory, skill) = skill_directory(directory)?;
    let dirs = env::directories()?;
    let config_path = if cli.global {
        let path = dirs.config_dir().join("skills.toml");
        match std::fs::symlink_metadata(&path) {
            Ok(_) => Some(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        }
    } else {
        cli.manifest.as_deref().map(paths::absolute).transpose()?
    };
    let mut manifest = match &config_path {
        Some(path) => config::read_manifest(path)?,
        None => config::Manifest::parse("schema_version = 1\n[project]\nname = 'local-skill'")?,
    };
    manifest.enable_local_skill_sources();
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
    let lock_path = directory.join("skill.lock");
    let mut provider = Provider::new(
        &manifest,
        dirs.cache_dir().join("content-v1"),
        cli.offline,
        cli.strict_metadata,
    )?;
    let Action::Install {
        dry_run,
        update,
        locked,
    } = action
    else {
        let installation = local::Installation::new(&skill.name, None, false)?;
        let mut lock = Resolver::new(&manifest, &mut provider, None, BTreeSet::new())
            .resolve_checked(
                |_| false,
                |lock| {
                    let conflicts = installation.conflicts(lock);
                    if conflicts.is_empty() {
                        Ok(())
                    } else {
                        Err(Error::new("INSTALL_CONFLICT", conflicts.join("\n"), 1))
                    }
                },
            )?;
        lock.manifest_digest = declaration_digest;
        if cli.strict_metadata {
            strict(&lock)?;
        }
        report_warnings(&lock, cli.offline);
        config::write_lock(&lock_path, &lock)?;
        return Output::json(serde_json::json!({
            "skill": skill.name,
            "lock": lock_path,
            "packages": lock.packages.len(),
            "manifest_digest": lock.manifest_digest,
        }));
    };
    let standalone = if locked {
        let lock = read_skill_lock(&lock_path)?;
        if lock.manifest_digest != declaration_digest {
            return Err(Error::new(
                "MANIFEST_CHANGED",
                "Local Skill dependency declaration changed",
                1,
            )
            .hint(LOCK_HINT));
        }
        check_locked_edges(
            &manifest,
            &lock,
            &skill.name,
            &lock.roots,
            &manifest.dependencies,
        )?;
        Some(lock)
    } else {
        None
    };
    let target = directory
        .parent()
        .ok_or_else(|| Error::new("PATH", "A Skill directory must have a parent", 2))?;
    let render = |lock: Option<&Lock>, plan: installer::Plan| {
        let actions: BTreeMap<_, _> = plan
            .changes
            .iter()
            .filter(|c| c.action != "remove")
            .map(|c| (c.package.as_str(), c.action.as_str()))
            .collect();
        let packages: Vec<_> = lock
            .into_iter()
            .flat_map(|lock| &lock.packages)
            .map(|(id, p)| {
                serde_json::json!({
                    "package": id,
                    "directory": p.directory,
                    "version": p.candidate.version,
                    "revision": p.candidate.revision,
                    "action": if !plan.conflicts.is_empty() {
                        "blocked"
                    } else {
                        actions.get(id.as_str()).copied().unwrap_or("reuse")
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
                "digest": declaration_digest,
            },
            "packages": packages,
            "changes": plan.changes,
            "conflicts": plan.conflicts,
        }))?;
        output.exit_code = u8::from(!plan.conflicts.is_empty());
        Ok(output)
    };
    let mut previous = installer::read(target, local::OWNER)?;
    let mut guard = None;
    if !dry_run && (previous.is_some() || local::pending(target)) {
        guard = Some(installer::acquire(target, local::OWNER)?);
        previous = installer::read(target, local::OWNER)?;
    }
    let pinned = if locked || update {
        None
    } else {
        previous
            .as_ref()
            .map(|state| local::root_lock(state, &skill.name))
            .transpose()?
            .flatten()
    };
    let installation = local::Installation::new(&skill.name, previous.as_ref(), update || locked)?;
    let reused = pinned.is_some();
    let lock = if let Some(lock) = standalone {
        lock
    } else if let Some(pinned) = pinned {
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
        let mut rejected = None;
        provider.use_installed_content(target);
        let result = Resolver::new(
            &manifest,
            &mut provider,
            previous.as_ref().map(|s| &s.lock),
            BTreeSet::new(),
        )
        .resolve_checked(
            |id| installation.fixed(id),
            |lock| {
                let conflicts = installation.conflicts(lock);
                if conflicts.is_empty() {
                    return Ok(());
                }
                // Keep the first complete graph for conflict previews.
                rejected.get_or_insert_with(|| lock.clone());
                Err(Error::new("INSTALL_CONFLICT", conflicts.join("\n"), 1))
            },
        );
        let mut lock = match result {
            Err(error) if error.code == "INSTALL_CONFLICT" && rejected.is_none() => {
                return render(
                    None,
                    installer::Plan {
                        conflicts: vec![error.message.into()],
                        changes: vec![],
                    },
                );
            }
            Err(error) if resolver::backtrack(&error) => rejected.ok_or(error)?,
            result => result?,
        };
        lock.manifest_digest.clone_from(&declaration_digest);
        lock
    };
    if cli.strict_metadata {
        strict(&lock)?;
    }
    report_warnings(&lock, cli.offline);
    let prepared = installation.prepare(target, &lock)?;
    if prepared.plan.conflicts.is_empty() {
        let additions: BTreeSet<_> = prepared
            .plan
            .changes
            .iter()
            .filter(|change| change.action != "remove")
            .map(|change| change.package.as_str())
            .collect();
        if locked {
            verify_locked_packages(&manifest, &lock, target, &additions, &mut provider)?;
        } else {
            if reused {
                lock.check_skill_dependencies(&skill.name, &lock.roots, &skill)?;
            }
            for (id, package) in &lock.packages {
                let root = if additions.contains(id.as_str()) {
                    provider.ensure(package)?
                } else {
                    target.join(&package.directory)
                };
                if reused {
                    let installed = store::validate_skill(&root, package)?;
                    lock.check_skill_dependencies(id, &package.dependencies, &installed)?;
                }
            }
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
    render(Some(&lock), plan)
}

fn read_skill_lock(path: &Path) -> Result<Lock> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(
                Error::new("LOCK_REQUIRED", "Local Skill requires skill.lock", 1).hint(LOCK_HINT),
            );
        }
        result => {
            result?;
        }
    }
    config::read_lock(path)
}

fn check_locked_edges(
    manifest: &config::Manifest,
    lock: &Lock,
    parent: &str,
    edges: &BTreeMap<String, Edge>,
    dependencies: &BTreeMap<String, Dependency>,
) -> Result<()> {
    let invalid = |message| Error::new("LOCK_INVALID", message, 1).package(parent);
    if edges.len() != dependencies.len() {
        return Err(invalid(
            "Locked dependency count differs from its declaration".to_owned(),
        ));
    }
    for (alias, dependency) in dependencies {
        let source = manifest.source(dependency)?;
        let package = edges
            .get(alias)
            .filter(|edge| edge.package == source.id() && edge.request == dependency.request())
            .map(|edge| &lock.packages[&edge.package])
            .filter(|package| resolver::matches_request(package, dependency))
            .ok_or_else(|| {
                invalid(format!(
                    "Locked dependency {alias} does not satisfy its declaration"
                ))
            })?;
        if let Some(name) = &dependency.expected_skill_name {
            package.check_skill_name(name)?;
        }
    }
    Ok(())
}

fn verify_locked_packages(
    manifest: &config::Manifest,
    lock: &Lock,
    target: &Path,
    additions: &BTreeSet<&str>,
    provider: &mut Provider<'_>,
) -> Result<()> {
    let mut pending: Vec<_> = lock.roots.values().collect();
    let mut checked = BTreeSet::new();
    while let Some(edge) = pending.pop() {
        let id = edge.package.as_str();
        if !checked.insert(id) {
            continue;
        }
        let package = &lock.packages[id];
        let root = if additions.contains(id) {
            provider.ensure(package)?
        } else {
            let root = target.join(&package.directory);
            store::validate_skill(&root, package)?;
            root
        };
        let metadata =
            sources::metadata(manifest, &package.source, &package.candidate, &root, false)?;
        if json_digest(&metadata)? != json_digest(&package.metadata)? {
            return Err(Error::new(
                "LOCK_INVALID",
                "Locked metadata differs from verified Skill content",
                1,
            )
            .package(id));
        }
        check_locked_edges(
            manifest,
            lock,
            id,
            &package.dependencies,
            &metadata.dependencies,
        )?;
        pending.extend(package.dependencies.values());
    }
    Ok(())
}
