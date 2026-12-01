//! Additive installation of dependency graphs beside existing local Skills.
use super::{Installed, Plan, TargetGuard, apply, control, plan, plan_against};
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
                !safe_name(alias)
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
    let mut packages = BTreeMap::new();
    let mut pending: Vec<_> = root.dependencies.values().collect();
    while let Some(edge) = pending.pop() {
        if packages.contains_key(&edge.package) {
            continue;
        }
        let p = state.lock.packages.get(&edge.package).ok_or_else(|| {
            Error::new(
                "INSTALL_RECORD",
                "Missing local dependency in installation record",
                1,
            )
        })?;
        pending.extend(p.dependencies.values());
        packages.insert(edge.package.clone(), p.clone());
    }
    Ok(Some(Lock {
        schema_version: SCHEMA,
        resolver_version: RESOLVER.into(),
        manifest_digest: root.declaration_digest.clone(),
        roots: root.dependencies.clone(),
        packages,
    }))
}

pub struct Prepared {
    pub plan: Plan,
    record: Option<Installed>,
}

impl Prepared {
    pub fn needs_commit(&self) -> bool {
        self.record.is_some()
    }

    pub fn deploy(self, target: &Path, cache: &store::Store, _guard: &TargetGuard) -> Result<Plan> {
        if let Some(record) = self.record {
            let current = plan(target, OWNER, &record.lock)?;
            apply(target, record, current, cache, |_, _| Ok(()))
        } else {
            Ok(self.plan)
        }
    }
}

pub fn prepare(
    target: &Path,
    name: &str,
    lock: &Lock,
    previous: Option<&Installed>,
) -> Result<Prepared> {
    let mut roots = previous
        .map(|state| state.local_roots.clone())
        .unwrap_or_default();
    roots.insert(
        name.into(),
        LocalRoot {
            declaration_digest: lock.manifest_digest.clone(),
            dependencies: lock.roots.clone(),
        },
    );
    if roots.len() > MAX_PACKAGES {
        return fail("RESOURCE_LIMIT", "Too many local Skills share this target");
    }
    let mut packages = previous
        .map(|state| state.lock.packages.clone())
        .unwrap_or_default();
    let mut conflicts = vec![];
    let mut names: BTreeSet<_> = packages
        .values()
        .map(|package| directory_key(&package.directory))
        .collect();
    if names.contains(&directory_key(name)) {
        conflicts.push(format!(
            "Local root Skill {name} is already a managed dependency"
        ));
    }
    for (id, package) in &lock.packages {
        let key = directory_key(&package.directory);
        if roots.contains_key(&key) {
            conflicts.push(format!(
                "Dependency directory {} belongs to a local root Skill",
                package.directory
            ));
        } else if let Some(before) = packages.get(id) {
            if before.candidate != package.candidate
                || before.tree_sha256 != package.tree_sha256
                || !store::same_files(&before.files, &package.files)
                || before.dependencies != package.dependencies
                || before.metadata.dependency_metadata != package.metadata.dependency_metadata
                || before.metadata.metadata_digest != package.metadata.metadata_digest
            {
                conflicts.push(format!(
                    "Installed dependency {} cannot satisfy this lock ({id})",
                    before.directory
                ));
            }
        } else if names.insert(key) {
            packages.insert(id.clone(), package.clone());
        } else {
            conflicts.push(format!(
                "Dependency directory {} already belongs to another package",
                package.directory
            ));
        }
    }
    if !conflicts.is_empty() {
        return Ok(Prepared {
            plan: Plan {
                conflicts,
                changes: vec![],
            },
            record: None,
        });
    }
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
    let plan = plan_against(target, &aggregate, previous)?;
    let digest = json_digest(&aggregate)?;
    let record = if !plan.conflicts.is_empty()
        || previous.is_some_and(|state| state.lock_digest == digest)
        || (previous.is_none() && aggregate.packages.is_empty())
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
    Ok(Prepared { plan, record })
}
