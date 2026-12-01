//! Additive installation of dependency graphs beside existing local Skills.
use super::{Installed, Plan, TargetGuard, apply, control, plan_against, read};
use crate::{domain::*, store};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const OWNER: &str = "local-skill-dependencies-v1";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocalRoot {
    pub declaration_digest: String,
    pub dependencies: BTreeMap<String, Edge>,
}

pub(super) fn validate_record(state: &Installed) -> Result<()> {
    if state.owner != OWNER {
        return if state.local_roots.is_empty() {
            Ok(())
        } else {
            fail(
                "INSTALL_RECORD",
                "Project installation carries local Skill roots",
            )
        };
    }
    let roots = &state.local_roots;
    if roots.is_empty()
        || roots.len() > MAX_PACKAGES
        || state.lock.manifest_digest != json_digest(roots)?
    {
        return fail(
            "INSTALL_RECORD",
            "Invalid local Skill declarations or declaration digest",
        );
    }
    let directories: BTreeSet<_> = state
        .lock
        .packages
        .values()
        .map(|p| directory_key(&p.directory))
        .collect();
    for (name, root) in roots {
        if skill_name(name).as_ref().ok() != Some(name)
            || directories.contains(name)
            || !is_hex(&root.declaration_digest, 64)
            || root.dependencies.len() > MAX_PACKAGES
            || root.dependencies.iter().any(|(alias, edge)| {
                !deployment_name(alias)
                    || edge.request.is_empty()
                    || !state.lock.packages.contains_key(&edge.package)
            })
        {
            return fail("INSTALL_RECORD", format!("Invalid local Skill root {name}"));
        }
    }
    Ok(())
}

pub fn pending(target: &Path) -> bool {
    control(target).join("transaction.json").exists()
}

pub fn root_lock(state: &Installed, name: &str) -> Result<Option<Lock>> {
    let Some(root) = state.local_roots.get(name) else {
        return Ok(None);
    };
    let packages = reachable(state, [root])?
        .into_iter()
        .map(|id| (id.to_owned(), state.lock.packages[id].clone()))
        .collect();
    Ok(Some(Lock {
        schema_version: SCHEMA,
        resolver_version: RESOLVER.into(),
        manifest_digest: root.declaration_digest.clone(),
        roots: root.dependencies.clone(),
        packages,
    }))
}

fn reachable<'a>(
    state: &'a Installed,
    roots: impl IntoIterator<Item = &'a LocalRoot>,
) -> Result<BTreeSet<&'a str>> {
    let mut packages = BTreeSet::new();
    let mut pending: Vec<_> = roots
        .into_iter()
        .flat_map(|root| root.dependencies.values())
        .collect();
    while let Some(edge) = pending.pop() {
        if packages.insert(edge.package.as_str()) {
            let p = state.lock.packages.get(&edge.package).ok_or_else(|| {
                Error::new(
                    "INSTALL_RECORD",
                    "Missing local dependency in installation record",
                    1,
                )
            })?;
            pending.extend(p.dependencies.values());
        }
    }
    Ok(packages)
}

pub struct Prepared<'a> {
    pub plan: Plan,
    record: Option<Installed>,
    local_lock: &'a Lock,
}

impl Prepared<'_> {
    pub fn needs_commit(&self) -> bool {
        self.record.is_some()
    }

    pub fn deploy(self, target: &Path, cache: &store::Store, _guard: &TargetGuard) -> Result<Plan> {
        if let Some(record) = self.record {
            let previous = read(target, OWNER)?;
            let current = plan_against(
                target,
                &record.lock,
                previous.as_ref(),
                Some(self.local_lock),
            )?;
            apply(target, record, current, cache, |_, _| Ok(()))
        } else {
            Ok(self.plan)
        }
    }
}

pub struct Installation<'a> {
    name: &'a str,
    previous: Option<&'a Installed>,
    replaceable: BTreeSet<&'a str>,
    directories: BTreeMap<String, &'a str>,
}

impl<'a> Installation<'a> {
    pub fn new(name: &'a str, previous: Option<&'a Installed>, update: bool) -> Result<Self> {
        let mut installation = Self {
            name,
            previous,
            replaceable: BTreeSet::new(),
            directories: BTreeMap::new(),
        };
        if let Some(state) = previous {
            installation.directories = state
                .lock
                .packages
                .iter()
                .map(|(id, package)| (directory_key(&package.directory), id.as_str()))
                .collect();
            if update && state.local_roots.contains_key(name) {
                let other_roots = state
                    .local_roots
                    .iter()
                    .filter_map(|(other_name, root)| (other_name != name).then_some(root));
                let shared = reachable(state, other_roots)?;
                installation.replaceable = state
                    .lock
                    .packages
                    .keys()
                    .map(String::as_str)
                    .filter(|id| !shared.contains(id))
                    .collect();
            }
        }
        Ok(installation)
    }

    pub fn conflicts(&self, lock: &Lock) -> Vec<String> {
        let mut conflicts = vec![];
        if self.directories.contains_key(self.name) {
            conflicts.push(format!(
                "Local root Skill {} is already a managed dependency",
                self.name
            ));
        }
        for (id, package) in &lock.packages {
            let key = directory_key(&package.directory);
            if key == self.name
                || self
                    .previous
                    .is_some_and(|state| state.local_roots.contains_key(&key))
            {
                conflicts.push(format!(
                    "Dependency directory {} belongs to a local root Skill",
                    package.directory
                ));
            } else if let Some(existing) = self.directories.get(&key)
                && *existing != id
                && !self.replaceable.contains(existing)
            {
                conflicts.push(format!(
                    "Dependency directory {} already belongs to another package",
                    package.directory
                ));
            } else if let Some(before) = self.previous.and_then(|s| s.lock.packages.get(id))
                && !self.replaceable.contains(id.as_str())
                && !same_pin(before, package)
            {
                conflicts.push(format!(
                    "Installed dependency {} cannot satisfy this lock ({id})",
                    before.directory
                ));
            }
        }
        if let Some(state) = self.previous
            && !self.replaceable.is_empty()
        {
            self.check_retained_packages(lock, &state.lock, &mut conflicts);
        }
        conflicts
    }

    pub fn fixed(&self, id: &str) -> bool {
        !self.replaceable.contains(id)
            && self
                .previous
                .is_some_and(|state| state.lock.packages.contains_key(id))
    }

    fn check_retained_packages(&self, lock: &Lock, previous: &Lock, conflicts: &mut Vec<String>) {
        let names: BTreeSet<_> = lock
            .packages
            .values()
            .map(|package| directory_key(&package.directory))
            .collect();
        let replaced: BTreeSet<_> = self
            .replaceable
            .iter()
            .copied()
            .filter(|id| {
                let old = &previous.packages[*id];
                match lock.packages.get(*id) {
                    Some(new) => !same_pin(old, new),
                    None => names.contains(&directory_key(&old.directory)),
                }
            })
            .collect();
        // Packages left outside the new graph still use their previously resolved dependencies.
        for (id, package) in &previous.packages {
            if !lock.packages.contains_key(id) && !replaced.contains(id.as_str()) {
                for edge in package.dependencies.values() {
                    if replaced.contains(edge.package.as_str()) {
                        conflicts.push(format!(
                            "Retained dependency {} still requires {}",
                            package.directory, previous.packages[&edge.package].directory
                        ));
                    }
                }
            }
        }
    }

    pub fn prepare<'b>(&self, target: &Path, lock: &'b Lock) -> Result<Prepared<'b>> {
        let conflicts = self.conflicts(lock);
        if !conflicts.is_empty() {
            return Ok(Prepared {
                plan: Plan {
                    conflicts,
                    changes: vec![],
                },
                record: None,
                local_lock: lock,
            });
        }
        let mut roots = self
            .previous
            .map(|state| state.local_roots.clone())
            .unwrap_or_default();
        roots.insert(
            self.name.into(),
            LocalRoot {
                declaration_digest: lock.manifest_digest.clone(),
                dependencies: lock.roots.clone(),
            },
        );
        if roots.len() > MAX_PACKAGES {
            return fail("RESOURCE_LIMIT", "Too many local Skills share this target");
        }
        let names: BTreeSet<_> = lock
            .packages
            .values()
            .map(|package| directory_key(&package.directory))
            .collect();
        let mut packages = self
            .previous
            .map(|state| state.lock.packages.clone())
            .unwrap_or_default();
        packages.retain(|id, package| {
            !self.replaceable.contains(id.as_str())
                || !names.contains(&directory_key(&package.directory))
        });
        for (id, package) in &lock.packages {
            if self.replaceable.contains(id.as_str()) || !packages.contains_key(id) {
                packages.insert(id.clone(), package.clone());
            }
        }
        prepare(target, self.previous, roots, packages, lock)
    }
}

fn same_pin(before: &LockedPackage, after: &LockedPackage) -> bool {
    before.candidate == after.candidate
        && before.directory == after.directory
        && before.tree_sha256 == after.tree_sha256
        && store::same_files(&before.files, &after.files)
        && before.dependencies == after.dependencies
        && before.metadata.dependency_metadata == after.metadata.dependency_metadata
        && before.metadata.metadata_digest == after.metadata.metadata_digest
}

fn prepare<'a>(
    target: &Path,
    previous: Option<&Installed>,
    roots: BTreeMap<String, LocalRoot>,
    packages: BTreeMap<String, LockedPackage>,
    local_lock: &'a Lock,
) -> Result<Prepared<'a>> {
    let aggregate = Lock {
        schema_version: SCHEMA,
        resolver_version: RESOLVER.into(),
        manifest_digest: json_digest(&roots)?,
        roots: packages
            .iter()
            .map(|(id, package)| {
                (
                    id.clone(),
                    Edge {
                        package: id.clone(),
                        request: package.acquisition.request(),
                    },
                )
            })
            .collect(),
        packages,
    };
    let plan = plan_against(target, &aggregate, previous, Some(local_lock))?;
    let digest = json_digest(&aggregate)?;
    let record = if !plan.conflicts.is_empty()
        || (plan.changes.is_empty() && previous.is_some_and(|state| state.lock_digest == digest))
    {
        None
    } else {
        let state = Installed {
            schema_version: SCHEMA,
            owner: OWNER.into(),
            lock_digest: digest,
            lock: aggregate,
            local_roots: roots,
        };
        super::validate_record(&state, OWNER)?;
        Some(state)
    };
    Ok(Prepared {
        plan,
        record,
        local_lock,
    })
}
