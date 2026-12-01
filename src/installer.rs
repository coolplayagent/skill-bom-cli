//! Per-target ownership, preflight, journaled directory replacement and recovery.
use crate::domain::*;
use crate::{paths, store};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[path = "installer/local.rs"]
pub mod local;

const MAX_STATE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_JOURNAL_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    pub schema_version: u32,
    pub owner: String,
    pub lock_digest: String,
    pub lock: Lock,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub local_roots: BTreeMap<String, local::LocalRoot>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub directory: String,
    pub action: String,
    pub package: String,
}

impl Change {
    fn creates_directory(&self) -> bool {
        matches!(self.action.as_str(), "add" | "restore")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub conflicts: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Verification {
    pub packages: BTreeMap<String, String>,
    pub unmanaged: Vec<String>,
    pub lock_differs: bool,
    pub issues: Vec<String>,
}
impl Verification {
    pub fn clean(&self) -> bool {
        !self.lock_differs
            && self.issues.is_empty()
            && self.packages.values().all(|v| v == "verified")
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    schema_version: u32,
    committed: bool,
    old: Option<Installed>,
    new: Installed,
    changes: Vec<Change>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    schema_version: u32,
    owner: String,
}
fn control(target: &Path) -> PathBuf {
    target.join(".skill-bom")
}
fn ownership(target: &Path, owner: &str) -> Result<()> {
    paths::no_symlink(target)?;
    let path = control(target).join("owner.json");
    if path.exists() {
        let record: Owner = serde_json::from_slice(&paths::read(&path, 4096)?)?;
        if record.schema_version != SCHEMA || record.owner != owner {
            return fail(
                "TARGET_OWNERSHIP",
                "Target belongs to a different installation environment",
            );
        }
    } else if control(target).exists() {
        return fail(
            "UNMANAGED_CONTROL",
            "Existing .skill-bom directory has no ownership record",
        );
    }
    Ok(())
}
pub fn read(target: &Path, owner: &str) -> Result<Option<Installed>> {
    ownership(target, owner)?;
    let path = control(target).join("state.json");
    if !path.exists() {
        return Ok(None);
    }
    let state: Installed = serde_json::from_slice(&paths::read(&path, MAX_STATE_BYTES)?)?;
    validate_record(&state, owner)?;
    Ok(Some(state))
}

fn validate_record(state: &Installed, owner: &str) -> Result<()> {
    if state.schema_version != SCHEMA
        || state.owner != owner
        || state.lock_digest != json_digest(&state.lock)?
    {
        return fail("INSTALL_RECORD", "Invalid installation record");
    }
    state.lock.validate()?;
    local::validate_record(state)
}
pub fn verify(target: &Path, state: &Installed, current: &Lock) -> Result<Verification> {
    verify_for_agent(target, state, current, None)
}
pub fn verify_for_agent(
    target: &Path,
    state: &Installed,
    current: &Lock,
    agent: Option<Agent>,
) -> Result<Verification> {
    let mut result = verify_content(target, state, current)?;
    for (id, p) in &state.lock.packages {
        if result.packages.get(id).is_some_and(|s| s == "verified") {
            let validation = store::validate_skill(&target.join(&p.directory), p)
                .and_then(|meta| agent.map_or(Ok(()), |a| a.validate_name(&meta.name)));
            if let Err(error) = validation {
                result.issues.push(format!("Skill {id}: {error}"));
            }
        }
    }
    Ok(result)
}
fn verify_content(target: &Path, state: &Installed, current: &Lock) -> Result<Verification> {
    ownership(target, &state.owner)?;
    let mut result = Verification {
        packages: BTreeMap::new(),
        unmanaged: vec![],
        lock_differs: state.lock_digest != json_digest(current)?,
        issues: vec![],
    };
    let names: BTreeSet<_> = state
        .lock
        .packages
        .values()
        .map(|p| p.directory.as_str())
        .collect();
    for (id, p) in &state.lock.packages {
        let path = target.join(&p.directory);
        let status = match store::inventory(&path) {
            Ok(files) if store::matches_tree(&files, p) => "verified",
            Ok(_) => "modified",
            Err(_) if is_missing(&path) => "missing",
            Err(_) => "unreadable_or_unsafe",
        };
        result.packages.insert(id.clone(), status.into());
    }
    if target.exists() {
        for entry in std::fs::read_dir(target)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != ".skill-bom" && !names.contains(name.as_str()) {
                result.unmanaged.push(name);
            }
        }
    }
    result.unmanaged.sort();
    if control(target).join("transaction.json").exists() {
        result.issues.push(
            "Unfinished transaction; run install to recover before reading installed content"
                .into(),
        );
    }
    Ok(result)
}

fn is_missing(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

pub fn plan(target: &Path, owner: &str, lock: &Lock) -> Result<Plan> {
    let old = read(target, owner)?;
    plan_against(target, lock, old.as_ref(), None)
}
fn plan_against(
    target: &Path,
    lock: &Lock,
    old: Option<&Installed>,
    local_lock: Option<&Lock>,
) -> Result<Plan> {
    lock.validate()?;
    let mut plan = Plan {
        changes: vec![],
        conflicts: vec![],
    };
    let desired: BTreeMap<_, _> = lock
        .packages
        .iter()
        .map(|(id, p)| (p.directory.as_str(), (id, p)))
        .collect();
    let previous: BTreeMap<_, _> = old
        .map(|s| {
            s.lock
                .packages
                .iter()
                .map(|(id, p)| (p.directory.as_str(), (id, p)))
                .collect()
        })
        .unwrap_or_default();
    let mut existing = BTreeMap::new();
    if target.exists() {
        for e in std::fs::read_dir(target)? {
            let name = e?.file_name().to_string_lossy().into_owned();
            existing.insert(directory_key(&name), name);
        }
    }
    let mut allowed_missing = BTreeSet::new();
    for (name, (id, p)) in &desired {
        if let Some((previous_id, before)) = previous.get(name) {
            let content_changed =
                p.tree_sha256 != before.tree_sha256 || !store::same_files(&p.files, &before.files);
            let restore = local_lock.is_some_and(|lock| lock.packages.contains_key(*id));
            // Retained dependencies of other roots may be absent until their own install runs.
            if local_lock.is_some()
                && (restore || (*id == *previous_id && !content_changed))
                && !existing.contains_key(&directory_key(name))
                && is_missing(&target.join(name))
            {
                if restore {
                    plan.changes.push(Change {
                        directory: (*name).into(),
                        action: "restore".into(),
                        package: (*id).clone(),
                    });
                }
                allowed_missing.insert(previous_id.as_str());
            } else if content_changed {
                plan.changes.push(Change {
                    directory: (*name).into(),
                    action: "replace".into(),
                    package: (*id).clone(),
                });
            }
        } else if let Some(found) = existing.get(&directory_key(name)) {
            plan.conflicts
                .push(format!("Unmanaged directory collision: {found}"));
        } else {
            plan.changes.push(Change {
                directory: (*name).into(),
                action: "add".into(),
                package: (*id).clone(),
            });
        }
    }
    for (name, (id, _)) in &previous {
        if !desired.contains_key(name) {
            plan.changes.push(Change {
                directory: (*name).into(),
                action: "remove".into(),
                package: (*id).clone(),
            });
        }
    }
    if let Some(old) = &old {
        let status = verify_content(target, old, &old.lock)?;
        for (id, s) in status.packages {
            if s != "verified" && !(s == "missing" && allowed_missing.contains(id.as_str())) {
                plan.conflicts.push(format!(
                    "Managed package {id} is {s}; preserve or restore local changes first"
                ));
            }
        }
        plan.conflicts.extend(status.issues);
    }
    plan.changes.sort_by(|a, b| a.directory.cmp(&b.directory));
    Ok(plan)
}
pub struct TargetGuard {
    _file: std::fs::File,
}
pub fn acquire(target: &Path, owner: &str) -> Result<TargetGuard> {
    paths::no_symlink(target)?;
    let dir = control(target);
    let existed = dir.exists();
    if existed {
        ownership(target, owner)?;
    }
    std::fs::create_dir_all(&dir)?;
    paths::no_symlink(&dir.join("write.lock"))?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("write.lock"))?;
    fs2::FileExt::try_lock_exclusive(&file)
        .map_err(|_| Error::new("TARGET_BUSY", "Another installation is using the target", 2))?;
    if dir.join("owner.json").exists() {
        ownership(target, owner)?;
    } else {
        let entries = std::fs::read_dir(&dir)?.collect::<std::io::Result<Vec<_>>>()?;
        if entries.iter().any(|e| e.file_name() != "write.lock") {
            return fail(
                "UNMANAGED_CONTROL",
                "Refusing to adopt an unrecognized control directory",
            );
        }
        paths::atomic_write(
            &dir.join("owner.json"),
            &serde_json::to_vec(&Owner {
                schema_version: SCHEMA,
                owner: owner.into(),
            })?,
        )?;
    }
    let guard = TargetGuard { _file: file };
    recover(target, owner, &guard)?;
    Ok(guard)
}
pub fn deploy(
    target: &Path,
    owner: &str,
    lock: &Lock,
    cache: &store::Store,
    guard: &TargetGuard,
) -> Result<Plan> {
    deploy_with_hook(target, owner, lock, cache, guard, |_, _| Ok(()))
}
/// Fault injection hook is part of the deterministic transaction test boundary.
pub fn deploy_with_hook(
    target: &Path,
    owner: &str,
    lock: &Lock,
    cache: &store::Store,
    _guard: &TargetGuard,
    hook: impl FnMut(&str, usize) -> Result<()>,
) -> Result<Plan> {
    for package in lock.packages.values() {
        store::validate_skill(&cache.get(package)?, package)?;
    }
    let plan = plan(target, owner, lock)?;
    apply(
        target,
        Installed {
            schema_version: SCHEMA,
            owner: owner.into(),
            lock_digest: json_digest(lock)?,
            lock: lock.clone(),
            local_roots: BTreeMap::new(),
        },
        plan,
        cache,
        hook,
    )
}

fn apply(
    target: &Path,
    new: Installed,
    plan: Plan,
    cache: &store::Store,
    mut hook: impl FnMut(&str, usize) -> Result<()>,
) -> Result<Plan> {
    if !plan.conflicts.is_empty() {
        return fail("INSTALL_CONFLICT", plan.conflicts.join("; "));
    }
    let new_bytes = serde_json::to_vec_pretty(&new)?;
    if new_bytes.len() as u64 > MAX_STATE_BYTES {
        return fail(
            "RESOURCE_LIMIT",
            "Installation record exceeds the byte budget",
        );
    }
    let mut journal = Journal {
        schema_version: SCHEMA,
        committed: false,
        old: read(target, &new.owner)?,
        new,
        changes: plan.changes.clone(),
    };
    let journal_bytes = serde_json::to_vec(&journal)?;
    if journal_bytes.len() as u64 > MAX_JOURNAL_BYTES {
        return fail(
            "RESOURCE_LIMIT",
            "Installation journal exceeds the byte budget",
        );
    }
    let dir = control(target);
    let txn = dir.join("transaction");
    paths::no_symlink(&txn)?;
    if txn.exists() {
        std::fs::remove_dir_all(&txn)?;
    }
    std::fs::create_dir_all(txn.join("staged"))?;
    std::fs::create_dir_all(txn.join("backup"))?;
    // All bytes are verified and staged before publishing the journal or replacing a package.
    for change in &plan.changes {
        if change.action != "remove" {
            let p = &journal.new.lock.packages[&change.package];
            let source = cache.get(p)?;
            store::copy_tree(
                &source,
                &txn.join("staged").join(&change.directory),
                &p.files,
            )?;
        }
    }
    let journal_path = dir.join("transaction.json");
    paths::atomic_write(&journal_path, &journal_bytes)?;
    let operation: Result<()> = (|| {
        for (index, change) in journal.changes.iter().enumerate() {
            crate::process::check_interrupt()?;
            hook("before", index)?;
            let path = target.join(&change.directory);
            if !change.creates_directory() {
                std::fs::rename(&path, txn.join("backup").join(&change.directory))?;
                paths::sync_dir(target)?;
            }
            hook("backed_up", index)?;
            if change.action != "remove" {
                std::fs::rename(txn.join("staged").join(&change.directory), &path)?;
                paths::sync_dir(target)?;
            }
            hook("replaced", index)?;
        }
        paths::atomic_write(&dir.join("state.json"), &new_bytes)?;
        hook("recorded", journal.changes.len())?;
        journal.committed = true;
        paths::atomic_write(&journal_path, &serde_json::to_vec(&journal)?)?;
        Ok(())
    })();
    if let Err(error) = operation {
        if let Err(recovery) = rollback(target, &journal) {
            return Err(Error::new(
                "RECOVERY_REQUIRED",
                format!("{}; rollback failed: {}", error.code, recovery.code),
                2,
            )
            .hint("Keep .skill-bom intact and run install again to recover."));
        }
        cleanup(target)?;
        return Err(error);
    }
    cleanup(target)?;
    Ok(plan)
}
fn validate_journal(j: &Journal, owner: &str) -> Result<()> {
    if j.schema_version != SCHEMA {
        return fail("TRANSACTION_INVALID", "Invalid transaction schema version");
    }
    validate_record(&j.new, owner)
        .map_err(|e| Error::new("TRANSACTION_INVALID", e.message, e.exit_code))?;
    if let Some(old) = &j.old {
        validate_record(old, owner)
            .map_err(|e| Error::new("TRANSACTION_INVALID", e.message, e.exit_code))?;
    }
    let mut names = BTreeSet::new();
    for c in &j.changes {
        if !deployment_name(&c.directory)
            || !names.insert(directory_key(&c.directory))
            || !["add", "replace", "remove", "restore"].contains(&c.action.as_str())
            || (c.action == "restore" && owner != local::OWNER)
        {
            return fail("TRANSACTION_INVALID", "Invalid transaction operation");
        }
        let old_has = j
            .old
            .as_ref()
            .is_some_and(|s| s.lock.packages.values().any(|p| p.directory == c.directory));
        let new_has = j
            .new
            .lock
            .packages
            .values()
            .any(|p| p.directory == c.directory);
        if old_has != (c.action != "add") || new_has != (c.action != "remove") {
            return fail(
                "TRANSACTION_INVALID",
                "Transaction operation differs from inventory",
            );
        }
    }
    Ok(())
}
pub fn recover(target: &Path, owner: &str, _guard: &TargetGuard) -> Result<()> {
    let path = control(target).join("transaction.json");
    if !path.exists() {
        return Ok(());
    }
    let j: Journal = serde_json::from_slice(&paths::read(&path, MAX_JOURNAL_BYTES)?)?;
    validate_journal(&j, owner)?;
    if !j.committed {
        rollback(target, &j)?;
    }
    cleanup(target)
}
fn rollback(target: &Path, j: &Journal) -> Result<()> {
    let dir = control(target);
    let txn = dir.join("transaction");
    for c in j.changes.iter().rev() {
        let target_path = target.join(&c.directory);
        let backup = txn.join("backup").join(&c.directory);
        let staged = txn.join("staged").join(&c.directory);
        paths::no_symlink(&target_path)?;
        paths::no_symlink(&backup)?;
        paths::no_symlink(&staged)?;
        if backup.exists() {
            if target_path.exists() {
                std::fs::remove_dir_all(&target_path)?;
            }
            std::fs::rename(backup, target_path)?;
        } else if c.creates_directory() && !staged.exists() && target_path.exists() {
            std::fs::remove_dir_all(target_path)?;
        }
    }
    if let Some(old) = &j.old {
        paths::atomic_write(&dir.join("state.json"), &serde_json::to_vec_pretty(old)?)?;
    } else if dir.join("state.json").exists() {
        std::fs::remove_file(dir.join("state.json"))?;
    }
    paths::sync_dir(target)
}
fn cleanup(target: &Path) -> Result<()> {
    let dir = control(target);
    let txn = dir.join("transaction");
    paths::no_symlink(&txn)?;
    // The committed/rolled-back state is durable before removal of the journal.
    std::fs::remove_file(dir.join("transaction.json"))?;
    paths::sync_dir(&dir)?;
    if txn.exists() {
        std::fs::remove_dir_all(txn)?;
    }
    Ok(())
}
