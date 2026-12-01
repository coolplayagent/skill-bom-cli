//! Command orchestration. Core/source/store contracts remain independent of CLI rendering.
use crate::domain::*;
use crate::interfaces::{AuthCommand, BomFrom, Cli, Command, Format, Output, SchemaKind};
use crate::{auth, bom, config, env, installer, interfaces, paths, resolver, sources, store};
use std::collections::BTreeSet;
use std::io::Write;

#[path = "application/local.rs"]
mod local;

pub fn run(cli: &Cli) -> Result<Output> {
    if let Command::Schema { kind } = &cli.command {
        return schema(*kind);
    }
    if cli.format == Format::SpdxJson && !matches!(cli.command, Command::Bom { .. }) {
        return Err(Error::new(
            "FORMAT",
            "spdx-json is only available for bom",
            2,
        ));
    }
    if let Command::Auth { command } = &cli.command {
        return authenticate(command, cli.offline);
    }
    match &cli.command {
        Command::Lock {
            skill: Some(directory),
        } => {
            return local::run(cli, directory, local::Action::Lock);
        }
        Command::Bom {
            skill: Some(directory),
            from,
            timestamp,
        } => {
            return local::export_bom(cli, directory, *from, timestamp.as_deref());
        }
        Command::InstallDeps {
            directory,
            dry_run,
            update,
            locked,
        } => {
            return local::run(
                cli,
                directory,
                local::Action::Install {
                    dry_run: *dry_run,
                    update: *update,
                    locked: *locked,
                },
            );
        }
        _ => {}
    }
    let agent = cli.agent.as_deref().map(str::parse).transpose()?;
    let mut scope = config::Scope::with_agent(
        cli.manifest.as_deref(),
        cli.global,
        cli.target.as_deref(),
        agent,
    )?;
    if matches!(cli.command, Command::Init) {
        paths::no_symlink(&scope.manifest)?;
        std::fs::create_dir_all(scope.manifest.parent().unwrap())?;
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&scope.manifest)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    Error::new(
                        "MANIFEST_EXISTS",
                        "Manifest already exists; init never overwrites it",
                        1,
                    )
                } else {
                    e.into()
                }
            })?;
        file.write_all(
            b"schema_version = 1\n\n[project]\nname = \"my-project\"\n\n[dependencies]\n",
        )?;
        if let Some(agent) = agent {
            writeln!(file, "\n[install]\nagent = {:?}", agent.as_str())?;
        } else if cli.target.is_some() {
            let install = config::Install {
                target: Some(scope.target.to_string_lossy().into_owned()),
                agent: None,
            };
            let text =
                toml::to_string(&install).map_err(|e| Error::new("CONFIG", e.to_string(), 2))?;
            write!(file, "\n[install]\n{text}")?;
        }
        file.sync_all()?;
        return Output::json(serde_json::json!({"created":scope.manifest}));
    }
    let manifest = scope.load(cli.target.is_some())?;
    if scope.agent.is_some()
        && scope.target != scope.legacy_target
        && installer::read(&scope.legacy_target, &scope.owner).is_ok_and(|s| s.is_some())
    {
        eprintln!(
            "Legacy installation remains at {}. Use --target with that path to manage it explicitly.",
            scope.legacy_target.display()
        );
    }
    eprintln!(
        "manifest: {}\nlock: {}\ntarget: {}\nagent: {}",
        scope.manifest.display(),
        scope.lock.display(),
        scope.target.display(),
        scope.agent.map_or("custom", Agent::as_str)
    );
    match &cli.command {
        Command::Validate => {
            Output::json(serde_json::json!({"valid":true,"manifest_digest":manifest.digest()?}))
        }
        Command::Lock { skill: None } | Command::Update { .. } | Command::Sync { .. } => {
            if matches!(cli.command, Command::Sync { .. }) && cli.offline {
                return Err(Error::new(
                    "SYNC_OFFLINE",
                    "sync requires online version candidate queries",
                    2,
                ));
            }
            let old = optional_lock(&scope)?;
            let mut update = BTreeSet::new();
            if let Command::Update { alias } | Command::Sync { alias, .. } = &cli.command {
                if let Some(alias) = alias {
                    let d = manifest
                        .dependencies
                        .get(alias)
                        .ok_or_else(|| Error::new("ALIAS", "Unknown root dependency alias", 2))?;
                    update.insert(manifest.source(d)?.id());
                } else {
                    if let Some(old) = &old {
                        update.extend(old.packages.keys().cloned());
                    }
                    for d in manifest.dependencies.values() {
                        update.insert(manifest.source(d)?.id());
                    }
                }
            }
            let mut provider = sources::Provider::new(
                &manifest,
                scope.cache.clone(),
                cli.offline,
                cli.strict_metadata,
            )?;
            let lock = resolver::Resolver::new(&manifest, &mut provider, old.as_ref(), update)
                .resolve()?;
            validate_agent(&scope, &lock)?;
            if let Command::Sync { dry_run, .. } = &cli.command {
                if cli.strict_metadata {
                    strict(&lock)?;
                }
                provider.ensure_lock(&lock)?;
                report_warnings(&lock, false);
                let plan = if *dry_run {
                    installer::plan(&scope.target, &scope.owner, &lock)?
                } else {
                    let guard = installer::acquire(&scope.target, &scope.owner)?;
                    installer::deploy(&scope.target, &scope.owner, &lock, &provider.store, &guard)?
                };
                if !*dry_run {
                    config::write_lock(&scope.lock, &lock).map_err(|e| {
                        e.hint("Deployment succeeded but writing skills.lock failed. Run skill-bom sync again to reconcile the lock and installation record.")
                    })?;
                }
                let failed = !plan.conflicts.is_empty();
                let mut out = Output::json(serde_json::json!({
                    "lock":scope.lock,"packages":lock.packages.len(),"digest":json_digest(&lock)?,
                    "changes":plan.changes,"conflicts":plan.conflicts,
                    "agent":scope.agent,"target":scope.target
                }))?;
                out.exit_code = u8::from(failed);
                Ok(out)
            } else {
                config::write_lock(&scope.lock, &lock)?;
                report_warnings(&lock, cli.offline);
                Output::json(
                    serde_json::json!({"lock":scope.lock,"packages":lock.packages.len(),"digest":json_digest(&lock)?}),
                )
            }
        }
        Command::Install {
            locked,
            frozen,
            dry_run,
        } => {
            let existing = optional_lock(&scope)?;
            if (*locked || *frozen) && existing.is_none() {
                return fail("LOCK_REQUIRED", "--locked/--frozen requires skills.lock");
            }
            let offline = cli.offline || *frozen;
            let mut provider = sources::Provider::new(
                &manifest,
                scope.cache.clone(),
                offline,
                cli.strict_metadata,
            )?;
            let new = existing.is_none();
            let lock = match existing {
                Some(l) => {
                    if l.manifest_digest != manifest.digest()? {
                        return Err(Error::new(
                            "MANIFEST_CHANGED",
                            "Manifest differs from skills.lock",
                            1,
                        )
                        .hint("Run skill-bom lock to resolve the edited declaration."));
                    }
                    l
                }
                None => resolver::Resolver::new(&manifest, &mut provider, None, BTreeSet::new())
                    .resolve()?,
            };
            if cli.strict_metadata {
                strict(&lock)?;
            }
            validate_agent(&scope, &lock)?;
            provider.ensure_lock(&lock)?;
            report_warnings(&lock, offline);
            if *dry_run {
                let plan = installer::plan(&scope.target, &scope.owner, &lock)?;
                let failed = !plan.conflicts.is_empty();
                let mut out = install_output(&scope, plan)?;
                out.exit_code = u8::from(failed);
                return Ok(out);
            }
            if new {
                config::write_lock(&scope.lock, &lock)?;
            }
            let guard = installer::acquire(&scope.target, &scope.owner)?;
            let plan =
                installer::deploy(&scope.target, &scope.owner, &lock, &provider.store, &guard)?;
            install_output(&scope, plan)
        }
        Command::List => {
            let state = installer::read(&scope.target, &scope.owner)?;
            Output::json(
                serde_json::json!({"installed":state,"target":scope.target,"agent":scope.agent}),
            )
        }
        Command::Verify => {
            let lock = config::read_lock(&scope.lock)?;
            let state = installed(&scope)?;
            let status = installer::verify_for_agent(&scope.target, &state, &lock, scope.agent)?;
            let code = u8::from(!status.clean());
            let mut out = Output::json(status)?;
            out.exit_code = code;
            Ok(out)
        }
        Command::Tree => {
            let lock = config::read_lock(&scope.lock)?;
            let mut lines = vec![];
            let mut count = 0;
            for (alias, edge) in &lock.roots {
                lines.push(alias.clone());
                tree(&lock, &edge.package, 1, &mut lines, &mut count)?;
            }
            let mut out = Output::json(&lock)?;
            out.text = Some(lines.join("\n"));
            Ok(out)
        }
        Command::Why { package } => {
            let lock = config::read_lock(&scope.lock)?;
            let matches: Vec<_> = lock
                .packages
                .iter()
                .filter(|(id, p)| {
                    *id == package
                        || p.metadata.name == *package
                        || lock.roots.get(package).is_some_and(|e| e.package == **id)
                })
                .map(|(id, _)| id)
                .collect();
            if matches.len() != 1 {
                return fail(
                    "PACKAGE_QUERY",
                    "Package query is missing or ambiguous; use the full PackageId",
                );
            }
            let chains = lock.paths_to(matches[0])?;
            let mut out = Output::json(&chains)?;
            out.text = Some(
                chains
                    .iter()
                    .map(|p| p.join(" -> "))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            Ok(out)
        }
        Command::Bom {
            skill: None,
            from,
            timestamp,
        } => {
            let current = config::read_lock(&scope.lock)?;
            let (lock, verification) = match from {
                BomFrom::Lock => (current, None),
                BomFrom::Installed => {
                    let state = installed(&scope)?;
                    let status =
                        installer::verify_for_agent(&scope.target, &state, &current, scope.agent)?;
                    (state.lock, Some(status))
                }
            };
            bom_output(
                cli,
                &manifest.project.name,
                &lock,
                timestamp.as_deref(),
                verification,
            )
        }
        Command::Init
        | Command::Schema { .. }
        | Command::Auth { .. }
        | Command::Lock { skill: Some(_) }
        | Command::Bom { skill: Some(_), .. }
        | Command::InstallDeps { .. } => {
            unreachable!("handled before manifest loading")
        }
    }
}
fn bom_output(
    cli: &Cli,
    project: &str,
    lock: &Lock,
    timestamp: Option<&str>,
    verification: Option<installer::Verification>,
) -> Result<Output> {
    if cli.strict_metadata {
        strict(lock)?;
    }
    let code = u8::from(verification.as_ref().is_some_and(|v| !v.clean()));
    let bom = bom::native(project, lock, env::timestamp(timestamp)?, verification)?;
    let mut out = if cli.format == Format::SpdxJson {
        Output::json(bom::spdx(&bom)?)?
    } else {
        Output::json(bom)?
    };
    out.exit_code = code;
    Ok(out)
}

fn validate_agent(scope: &config::Scope, lock: &Lock) -> Result<()> {
    if let Some(agent) = scope.agent {
        for package in lock.packages.values() {
            agent
                .validate_name(&package.directory)
                .map_err(|e| e.package(&package.source.id()))?;
        }
    }
    Ok(())
}
fn install_output(scope: &config::Scope, plan: installer::Plan) -> Result<Output> {
    Output::json(serde_json::json!({
        "changes":plan.changes,"conflicts":plan.conflicts,
        "target":scope.target,"agent":scope.agent
    }))
}
fn authenticate(command: &AuthCommand, offline: bool) -> Result<Output> {
    let directories = env::directories()?;
    let root = directories.config_dir();
    match command {
        AuthCommand::Status { origin, all } => {
            if *all {
                interfaces::render_statuses(auth::Sessions::all_statuses(root, &env::SystemClock)?)
            } else {
                let sessions = auth::Sessions::for_origin(
                    root,
                    origin.as_deref().unwrap_or(auth::AGENTCENTER_ORIGIN),
                )?;
                interfaces::render_status(sessions.status(&env::SystemClock)?)
            }
        }
        AuthCommand::Logout { origin } => {
            let sessions = auth::Sessions::for_origin(root, origin)?;
            sessions.logout(&auth::SystemSecrets)?;
            let mut output =
                Output::json(serde_json::json!({"logged_out":true,"origin":sessions.origin()}))?;
            output.text = Some(format!(
                "Local credentials cleared for {}.",
                sessions.origin()
            ));
            Ok(output)
        }
        AuthCommand::Login {
            origin,
            username,
            password_stdin,
            token_stdin,
        } => {
            let sessions = auth::Sessions::for_origin(root, origin)?;
            if sessions.method() == crate::domain::auth::AuthMethod::Token {
                if *password_stdin {
                    return Err(Error::new(
                        "AUTH_INPUT",
                        "This origin uses token login; use --token-stdin",
                        2,
                    )
                    .phase("authentication"));
                }
                let (username, token) = interfaces::token_input(username.as_deref(), *token_stdin)?;
                let status = sessions
                    .tokens(&auth::SystemSecrets, &env::SystemClock)
                    .login_token(&username, &token)?;
                return interfaces::render_status(status);
            }
            if *token_stdin {
                return Err(Error::new(
                    "AUTH_INPUT",
                    "Official AgentCenter uses W3 login; use --password-stdin",
                    2,
                )
                .phase("authentication"));
            }
            if offline {
                return Err(Error::new(
                    "OFFLINE_MISS",
                    "W3 login requires network access",
                    2,
                ));
            }
            let (username, password) =
                interfaces::login_input(username.as_deref(), *password_stdin)?;
            let http = crate::net::Http::new(false)?;
            let gateway = auth::W3Gateway(&http);
            let status = sessions
                .service(&auth::SystemSecrets, &gateway, &env::SystemClock)
                .login(&username, &password)?;
            interfaces::render_status(status)
        }
    }
}
fn optional_lock(scope: &config::Scope) -> Result<Option<Lock>> {
    if scope.lock.exists() {
        Ok(Some(config::read_lock(&scope.lock)?))
    } else {
        Ok(None)
    }
}
fn installed(scope: &config::Scope) -> Result<installer::Installed> {
    installer::read(&scope.target, &scope.owner)?.ok_or_else(|| {
        Error::new(
            "NOT_INSTALLED",
            "No installation record in this environment",
            1,
        )
    })
}
fn strict(lock: &Lock) -> Result<()> {
    for (id, p) in &lock.packages {
        if !p.metadata.complete() {
            return Err(Error::new(
                "METADATA_UNKNOWN",
                "Incomplete Skill dependency metadata",
                1,
            )
            .package(id));
        }
    }
    Ok(())
}
fn report_warnings(lock: &Lock, offline: bool) {
    for (id, p) in &lock.packages {
        for message in &p.metadata.diagnostics {
            eprintln!("warning: {id}: {message}");
        }
        if p.evidence
            .scan
            .as_ref()
            .is_some_and(|s| s.status == "suspicious")
        {
            eprintln!(
                "warning: {id}: ClawHub scan was suspicious at the recorded observation time"
            );
        }
    }
    if offline {
        eprintln!("warning: offline; remote security status has not been refreshed");
    }
}
fn tree(
    lock: &Lock,
    id: &str,
    depth: usize,
    out: &mut Vec<String>,
    count: &mut usize,
) -> Result<()> {
    *count += 1;
    if *count > MAX_ATTEMPTS {
        return Err(Error::new(
            "RESOURCE_LIMIT",
            "Tree output exceeds path budget",
            2,
        ));
    }
    let p = &lock.packages[id];
    out.push(format!(
        "{}{} {} [{}]",
        "  ".repeat(depth),
        p.metadata.name,
        p.candidate.display(),
        id
    ));
    for e in p.dependencies.values() {
        tree(lock, &e.package, depth + 1, out, count)?;
    }
    Ok(())
}
fn schema(kind: SchemaKind) -> Result<Output> {
    use schemars::schema_for;
    let schema = match kind {
        SchemaKind::Manifest => schema_for!(config::Manifest),
        SchemaKind::Package => schema_for!(PackageManifest),
        SchemaKind::Lock => schema_for!(Lock),
        SchemaKind::Bom => schema_for!(bom::Bom),
        SchemaKind::Installed => schema_for!(installer::Installed),
        SchemaKind::Error => schema_for!(Error),
    };
    Output::json(schema)
}
/// Expose the shared cache boundary for embedding applications.
pub fn cache(scope: &config::Scope) -> store::Store {
    store::Store::new(scope.cache.clone())
}
