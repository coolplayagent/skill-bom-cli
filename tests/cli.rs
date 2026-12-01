mod common;
#[path = "cli/local_install.rs"]
mod local_install;
use common::{
    http::{Reply, Server},
    *,
};
use skill_bom::{config, domain::digest, process};
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn local_skill(parent: &Path, name: &str) -> std::path::PathBuf {
    let path = parent.join(name);
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(
        path.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Local entry point\n---\nLocal body.\n"),
    )
    .unwrap();
    path
}

fn run(root: &Path, args: &[&str]) -> Output {
    command(root, args).output().unwrap()
}
fn command(root: &Path, args: &[&str]) -> Command {
    let binary = Path::new(env!("CARGO_BIN_EXE_skill-bom"));
    let binary = if binary.is_absolute() {
        binary.to_path_buf()
    } else {
        std::env::current_dir().unwrap().join(binary)
    };
    let mut command = Command::new(binary);
    command
        .args(args)
        .current_dir(root)
        .env("SKILL_BOM_HOME", root.join("test-home"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("test-home/cache"))
        .env("APPDATA", root.join("config"))
        .env("LOCALAPPDATA", root.join("data"))
        .env("SOURCE_DATE_EPOCH", "1700000000")
        .env("HTTP_PROXY", "http://127.0.0.1:1")
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    command
}

#[test]
fn installs_wrapped_agentcenter_dependency_beside_local_skill() {
    let skill = b"---\nname: wiki-cli\ndescription: Test wiki\nmetadata:\n  requires: {tools: [wiki], retry: 2, interactive: false}\n---\nOpaque body.\n";
    let bytes = zip(&[
        ("wiki-cli/SKILL.md", skill),
        ("wiki-cli/references/wiki.md", b"Fixture reference"),
    ]);
    let server = Server::new(move |path, request| {
        assert!(
            request
                .to_ascii_lowercase()
                .contains("x-auth-token: fixture-w3-token")
        );
        if path.ends_with("skillId=wiki-cli") {
            return Reply::json(serde_json::json!({
                "code": 20000, "data": {"skillId": "wiki-cli", "latestVersion": "1.0.4"}
            }));
        }
        assert_eq!(path, "/mcpService/external/skills/v1/download");
        assert!(request.contains(r#""version":"1.0.4""#));
        Reply::bytes("application/zip", bytes.clone())
    });
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let target = local_skill(&root.join(".skills"), "wiki-dependent");
    std::fs::write(
        target.join("SKILL.md"),
        b"---\nname: wiki-dependent\ndescription: Uses Wiki\nmetadata:\n  dependencies:\n    skills: [{name: wiki-cli, version: '=1.0.4'}]\n---\n",
    ).unwrap();
    std::fs::write(
        root.join("registry.toml"),
        format!("schema_version=1\n[project]\nname='test'\n[registries.fixture]\nkind='agentcenter'\nurl={:?}\ntoken_env='SKILL_BOM_FIXTURE_W3_TOKEN'\n[skill_sources.wiki-cli]\nregistry='fixture'\npackage='wiki-cli'\n", server.url),
    ).unwrap();
    let output = command(
        root,
        &[
            "install-deps",
            ".skills/wiki-dependent",
            "--manifest",
            "registry.toml",
            "--format",
            "json",
        ],
    )
    .env("SKILL_BOM_FIXTURE_W3_TOKEN", "fixture-w3-token")
    .output()
    .unwrap();
    assert_eq!(json(output, 0)["changes"].as_array().unwrap().len(), 1);
    let installed = root.join(".skills/wiki-cli");
    assert_eq!(std::fs::read(installed.join("SKILL.md")).unwrap(), skill);
    assert!(installed.join("references/wiki.md").is_file());
    assert!(!installed.join("wiki-cli").exists());
    assert!(root.join(".skills/.skill-bom/state.json").is_file());
}

fn json(output: Output, code: i32) -> serde_json::Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.stdout.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let error = stderr.lines().last().unwrap();
        serde_json::from_str(error).unwrap()
    } else {
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

fn validate_spdx(spdx: &serde_json::Value) {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schemas/spdx-2.3.schema.json")).unwrap();
    let validator = jsonschema::JSONSchema::compile(&schema).unwrap();
    assert!(validator.is_valid(spdx), "{spdx}");
    skill_bom::bom::validate_references(spdx).unwrap();
}

#[test]
fn git_revision_lock_keeps_commit_with_frontmatter_version_fallback() {
    let project = tempfile::tempdir().unwrap();
    let repository = tempfile::tempdir().unwrap();
    let repo = repository.path();
    let helper = archive("helper", "1.0.0");
    let hash = digest(&helper);
    let server = Server::new(move |_, _| Reply::bytes("application/zip", helper.clone()));
    std::fs::write(
        repo.join("SKILL.md"),
        "---\nname: review\ndescription: Test skill\nmetadata: {version: '1.2.3'}\n---\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("skill.toml"),
        format!(
            "schema_version=1\n[package]\nname='review'\n[dependencies.helper]\nurl={:?}\nversion='=1.0.0'\nsha256='{hash}'\n",
            format!("{}/helper.zip", server.url)
        ),
    )
    .unwrap();
    process::git(Some(repo), &["init", "--quiet"]).unwrap();
    process::git(Some(repo), &["add", "SKILL.md", "skill.toml"]).unwrap();
    process::git(
        Some(repo),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "fixture",
        ],
    )
    .unwrap();
    process::git(Some(repo), &["tag", "--no-sign", "fixture-revision"]).unwrap();
    let commit =
        String::from_utf8(process::git(Some(repo), &["rev-parse", "HEAD"]).unwrap()).unwrap();
    let remote = "https://example.invalid/review";
    std::fs::write(
        project.path().join("skills.toml"),
        format!("schema_version=1\n[project]\nname='test'\n[dependencies.review]\ngit='{remote}'\nrev='fixture-revision'\n"),
    )
    .unwrap();
    let file_url = url::Url::from_file_path(repo).unwrap();
    let output = command(
        project.path(),
        &["lock", "--format", "json", "--strict-metadata"],
    )
    .env("GIT_CONFIG_COUNT", "1")
    .env("GIT_CONFIG_KEY_0", format!("url.{file_url}.insteadOf"))
    .env("GIT_CONFIG_VALUE_0", remote)
    .output()
    .unwrap();
    assert_eq!(json(output, 0)["packages"], 2);
    let lock = config::read_lock(&project.path().join("skills.lock")).unwrap();
    let review = &lock.packages[&lock.roots["review"].package];
    assert_eq!(review.candidate.revision.as_deref(), Some(commit.trim()));
    assert_eq!(review.candidate.selector, "fixture-revision");
    assert!(review.candidate.version.is_none());
    assert_eq!(
        lock.packages[&review.dependencies["helper"].package]
            .metadata
            .name,
        "helper"
    );
}

#[test]
fn complete_cli_archive_workflow_and_spdx_schema() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let archive = zip(&[
        (
            "SKILL.md",
            b"---\nname: example\ndescription: Test skill\nmetadata: {dependencies: legacy advisory}\n---\n",
        ),
        ("skill.toml", metadata("example", "1.0.0", "").as_bytes()),
    ]);
    let hash = digest(&archive);
    let server = Server::new(move |_, _| Reply::bytes("application/zip", archive.clone()));
    write_manifest(root, &format!("{}/skill.zip", server.url), &hash);
    assert_eq!(
        json(run(root, &["validate", "--format", "json"]), 0)["valid"],
        true
    );
    assert_eq!(
        json(run(root, &["lock", "--format", "json"]), 0)["packages"],
        1
    );
    assert!(!root.join(".agents/skills").exists());
    let lock_bytes = std::fs::read(root.join("skills.lock")).unwrap();
    let plan = json(
        run(
            root,
            &["install", "--dry-run", "--frozen", "--format", "json"],
        ),
        0,
    );
    assert_eq!(plan["changes"][0]["action"], "add");
    assert!(!root.join(".agents/skills").exists());
    json(run(root, &["install", "--locked", "--format", "json"]), 0);
    assert!(root.join(".agents/skills/example/SKILL.md").exists());
    assert_eq!(std::fs::read(root.join("skills.lock")).unwrap(), lock_bytes);
    json(
        run(
            root,
            &[
                "install",
                "--frozen",
                "--strict-metadata",
                "--format",
                "json",
            ],
        ),
        0,
    );
    let tree = run(root, &["tree"]);
    assert!(tree.status.success());
    assert!(String::from_utf8_lossy(&tree.stdout).contains("example 1.0.0"));
    let paths = json(run(root, &["why", "example", "--format", "json"]), 0);
    assert_eq!(paths.as_array().unwrap().len(), 1);
    assert!(run(root, &["why", "missing"]).status.code() == Some(1));
    assert!(json(run(root, &["list", "--format", "json"]), 0)["installed"].is_object());
    let verify = json(run(root, &["verify", "--format", "json"]), 0);
    assert_eq!(verify["lock_differs"], false);
    let bom = json(run(root, &["bom", "--format", "json"]), 0);
    assert_eq!(bom["view"], "lock");
    assert_eq!(bom["generated_at"], "2023-11-14T22:13:20Z");
    assert_eq!(bom["remote_status_refreshed"], false);
    let again = json(run(root, &["bom", "--format", "json"]), 0);
    assert_eq!(bom, again);
    let spdx = json(
        run(
            root,
            &[
                "bom",
                "--format",
                "spdx-json",
                "--timestamp",
                "2026-01-01T00:00:00Z",
            ],
        ),
        0,
    );
    validate_spdx(&spdx);
    std::fs::write(root.join(".agents/skills/example/SKILL.md"), "local edit").unwrap();
    json(run(root, &["verify", "--format", "json"]), 1);
    let drift = json(
        run(root, &["bom", "--from", "installed", "--format", "json"]),
        1,
    );
    assert_eq!(drift["view"], "installed");
    let output = run(root, &["install", "--frozen", "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("INSTALL_CONFLICT"));
    let changed = std::fs::read_to_string(root.join("skills.toml"))
        .unwrap()
        .replace("name='test'", "name='changed'");
    std::fs::write(root.join("skills.toml"), changed).unwrap();
    assert_eq!(run(root, &["install", "--locked"]).status.code(), Some(1));
}
#[test]
fn frontmatter_only_archives_resolve_direct_and_transitive_registry_dependencies() {
    let fixtures = [
        (
            "parser-package",
            "parser",
            "skills: [{name: tokenizer, version: '^1'}]",
        ),
        ("summarizer", "summarizer", "skills: []"),
        ("tokenizer", "tokenizer", "skills: []"),
    ]
    .map(|(slug, name, deps)| {
        let skill = format!(
            "---\nname: {name}\ndescription: Fixture\nmetadata:\n  dependencies:\n    {deps}\n---\n"
        );
        let archive = zip(&[("SKILL.md", skill.as_bytes())]);
        let dir = tempfile::tempdir().unwrap();
        skill_bom::store::extract(&archive, dir.path()).unwrap();
        let files = skill_bom::store::inventory(dir.path()).unwrap();
        (slug, archive, files)
    });
    let root_archive = zip(&[("SKILL.md", b"---\nname: example\ndescription: Test\nmetadata:\n  dependencies:\n    skills: [{name: parser, version: '>=1.0.0'}, {name: summarizer, version: '^1'}]\n---\n")]);
    let hash = digest(&root_archive);
    let server = Server::new(move |path, _| {
        if path == "/skill.zip" {
            return Reply::bytes("application/zip", root_archive.clone());
        }
        let (name, archive, files) = fixtures
            .iter()
            .find(|(name, _, _)| {
                path.starts_with(&format!("/api/v1/skills/{name}"))
                    || path.contains(&format!("slug={name}&"))
            })
            .unwrap_or_else(|| panic!("Unexpected request {path}"));
        if path.starts_with("/api/v1/download") {
            return Reply::bytes("application/zip", archive.clone());
        }
        if path.contains("/versions/") {
            return Reply::json(
                serde_json::json!({"skill":{"slug":name},"version":{"version":"1.0.0","files":files}}),
            );
        }
        if path.contains("/versions?") {
            return Reply::json(
                serde_json::json!({"items":[{"version":"1.0.0"}],"nextCursor":null}),
            );
        }
        Reply::json(
            serde_json::json!({"skill":{"slug":name},"owner":{"handle":"owner"},"latestVersion":{"version":"1.0.0"}}),
        )
    });
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let config = write_manifest(root, &format!("{}/skill.zip", server.url), &hash);
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str(&format!(
        "\n[registries.hub]\nkind='clawhub'\nurl={:?}\n",
        server.url
    ));
    for (name, slug) in [
        ("parser", "parser-package"),
        ("summarizer", "summarizer"),
        ("tokenizer", "tokenizer"),
    ] {
        text.push_str(&format!(
            "\n[skill_sources.{name}]\nregistry='hub'\npackage='@owner/{slug}'\n"
        ));
    }
    std::fs::write(config, &text).unwrap();
    json(
        run(root, &["install", "--strict-metadata", "--format", "json"]),
        0,
    );
    let lock_path = root.join("skills.lock");
    let mut lock = skill_bom::config::read_lock(&lock_path).unwrap();
    assert_eq!(lock.packages.len(), 4);
    for package in lock.packages.values() {
        assert_eq!(package.candidate.version.as_deref(), Some("1.0.0"));
        assert!(
            root.join(".agents/skills")
                .join(&package.directory)
                .join("SKILL.md")
                .is_file()
        );
    }
    let local = local_skill(&root.join("other skills"), "example");
    std::fs::write(
        local.join("SKILL.md"),
        b"---\nname: example\ndescription: Local root\nmetadata:\n  dependencies:\n    skills: [{name: parser, version: '^1'}]\n---\n",
    )
    .unwrap();
    let global_config = root.join("test-home/config");
    std::fs::create_dir_all(&global_config).unwrap();
    std::fs::write(global_config.join("skills.toml"), &text).unwrap();
    let local_install = json(
        run(
            root,
            &[
                "install-deps",
                "other skills/example",
                "--global",
                "--strict-metadata",
                "--format",
                "json",
            ],
        ),
        0,
    );
    assert_eq!(local_install["changes"].as_array().unwrap().len(), 2);
    assert!(root.join("other skills/tokenizer/SKILL.md").exists());
    assert!(!root.join("other skills/summarizer").exists());

    let wrong = tempfile::tempdir().unwrap();
    std::fs::write(
        wrong.path().join("skills.toml"),
        text.replace("@owner/parser-package", "@owner/summarizer"),
    )
    .unwrap();
    let error = json(
        run(
            wrong.path(),
            &["install", "--strict-metadata", "--format", "json"],
        ),
        1,
    );
    assert_eq!(error["error"]["code"], "SKILL_NAME_MISMATCH");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("parser")
    );
    assert!(!wrong.path().join("skills.lock").exists());
    assert!(!wrong.path().join(".agents/skills").exists());
    drop(server);
    json(
        run(
            root,
            &[
                "install",
                "--frozen",
                "--strict-metadata",
                "--format",
                "json",
            ],
        ),
        0,
    );
    let parent = lock
        .packages
        .get_mut(&lock.roots["example"].package)
        .unwrap();
    let parser = parent.dependencies["parser"].package.clone();
    let summarizer = parent.dependencies["summarizer"].package.clone();
    parent.dependencies.get_mut("parser").unwrap().package = summarizer;
    parent.dependencies.get_mut("summarizer").unwrap().package = parser;
    skill_bom::config::write_lock(&lock_path, &lock).unwrap();
    assert_eq!(
        json(run(root, &["install", "--frozen", "--format", "json"]), 1)["error"]["code"],
        "SKILL_NAME_MISMATCH"
    );
}

#[test]
fn init_update_scope_flags_errors_and_schema_exports() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    json(run(root, &["init", "--format", "json"]), 0);
    assert_eq!(run(root, &["init"]).status.code(), Some(1));
    assert_eq!(run(root, &["install", "--locked"]).status.code(), Some(1));
    assert_eq!(run(root, &["install", "--frozen"]).status.code(), Some(1));
    assert_eq!(
        run(root, &["validate", "--format", "spdx-json"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(run(root, &["verify"]).status.code(), Some(2));
    json(run(root, &["install", "--format", "json"]), 0);
    json(run(root, &["update", "--format", "json"]), 0);
    assert_eq!(run(root, &["update", "missing"]).status.code(), Some(2));
    json(run(root, &["init", "--global", "--format", "json"]), 0);
    json(run(root, &["install", "--global", "--format", "json"]), 0);
    let override_target = root.join("override");
    json(
        run(
            root,
            &[
                "install",
                "--target",
                override_target.to_str().unwrap(),
                "--format",
                "json",
            ],
        ),
        0,
    );
    assert_eq!(
        run(
            root,
            &[
                "install",
                "--global",
                "--target",
                override_target.to_str().unwrap()
            ]
        )
        .status
        .code(),
        Some(1)
    );
    assert_eq!(
        run(root, &["bom", "--timestamp", "bad"]).status.code(),
        Some(2)
    );
    for kind in ["manifest", "package", "lock", "bom", "installed", "error"] {
        let value = json(run(root, &["schema", kind, "--format", "json"]), 0);
        let checked: serde_json::Value = serde_json::from_slice(
            &std::fs::read(repository_root().join(format!("schemas/{kind}.schema.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(value, checked, "{kind}");
    }
    assert!(run(root, &["--help"]).status.success());
    assert_eq!(run(root, &["not-a-command"]).status.code(), Some(2));
    assert!(run(root, &["--version"]).status.success());
}
#[test]
fn locked_offline_missing_cache_and_strict_legacy_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let archive = zip(&[(
        "SKILL.md",
        b"---\nname: legacy\ndescription: Test skill\n---\noriginal",
    )]);
    let hash = digest(&archive);
    let server = Server::new(move |_, _| Reply::bytes("application/zip", archive.clone()));
    write_manifest(root, &format!("{}/legacy.zip", server.url), &hash);
    assert_eq!(run(root, &["install", "--offline"]).status.code(), Some(2));
    json(run(root, &["install", "--format", "json"]), 0);
    assert_eq!(
        run(root, &["install", "--strict-metadata"]).status.code(),
        Some(1)
    );
    assert_eq!(
        run(root, &["bom", "--strict-metadata"]).status.code(),
        Some(1)
    );
    let bom = json(run(root, &["bom", "--format", "json"]), 0);
    let p = bom["packages"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    assert_eq!(p["metadata"]["dependency_metadata"], "unknown");
    json(run(root, &["update", "example", "--format", "json"]), 0);
    let config = std::fs::read_to_string(root.join("skills.toml")).unwrap();
    std::fs::write(root.join("skills.toml"),format!("{config}\n[[package_metadata]]\nname='legacy'\ncomplete=true\n[package_metadata.source]\nurl={:?}\nversion='=1.0.0'\nsha256={hash:?}\n",format!("{}/legacy.zip",server.url))).unwrap();
    json(
        run(root, &["lock", "--strict-metadata", "--format", "json"]),
        0,
    );
    json(
        run(
            root,
            &[
                "install",
                "--frozen",
                "--strict-metadata",
                "--format",
                "json",
            ],
        ),
        0,
    );
    // Remove the isolated child-process cache while preserving installed content.
    #[cfg(target_os = "linux")]
    {
        std::fs::remove_dir_all(root.join("test-home/cache")).unwrap();
        assert_eq!(run(root, &["install", "--frozen"]).status.code(), Some(2));
    }
}

#[test]
fn json_input_errors_and_invalid_generation_time_are_structured() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bad = json(run(root, &["bad-command", "--format=json"]), 2);
    assert_eq!(bad["error"]["code"], "INPUT");
    let binary = Path::new(env!("CARGO_BIN_EXE_skill-bom"));
    let binary = if binary.is_absolute() {
        binary.to_path_buf()
    } else {
        std::env::current_dir().unwrap().join(binary)
    };
    let output = Command::new(&binary)
        .args(["init", "--format", "json"])
        .env("SKILL_BOM_HOME", "relative")
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(json(output, 2)["error"]["code"], "USER_DIRECTORY");
    json(run(root, &["init", "--format", "json"]), 0);
    json(run(root, &["lock", "--format", "json"]), 0);
    for epoch in ["invalid", "9999999999999999999", "9223372036854775807"] {
        let output = Command::new(&binary)
            .args(["bom", "--format", "json"])
            .env("SKILL_BOM_HOME", root.join("test-home"))
            .env("SOURCE_DATE_EPOCH", epoch)
            .current_dir(root)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("TIMESTAMP"));
    }
    let output = Command::new(&binary)
        .args(["bom", "--format", "json"])
        .env("SKILL_BOM_HOME", root.join("test-home"))
        .env_remove("SOURCE_DATE_EPOCH")
        .current_dir(root)
        .output()
        .unwrap();
    let value = json(output, 0);
    assert!(value["generated_at"].as_str().unwrap().ends_with('Z'));
}

#[test]
fn sync_resolves_previews_upgrades_and_preserves_lock_on_conflict() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let newer = Arc::new(AtomicBool::new(false));
    let failing = Arc::new(AtomicBool::new(false));
    let changed_content = Arc::new(AtomicBool::new(false));
    let newer_server = newer.clone();
    let failing_server = failing.clone();
    let changed_server = changed_content.clone();
    let server = Server::new(move |path, request| {
        if failing_server.load(Ordering::SeqCst) {
            return Reply::status(503, "unavailable");
        }
        let id = if path.contains("skillId=review") || request.contains("\"skillId\":\"review\"") {
            "review"
        } else if path.contains("skillId=child") || request.contains("\"skillId\":\"child\"") {
            "child"
        } else {
            "other"
        };
        let version = if newer_server.load(Ordering::SeqCst) {
            "1.1.0"
        } else {
            "1.0.0"
        };
        if path.contains("/get?") {
            return Reply::json(
                serde_json::json!({"code":20000,"data":{"skillId":id,"latestVersion":version}}),
            );
        }
        let selected = if request.contains("\"version\":\"1.0.0\"") {
            "1.0.0"
        } else {
            "1.1.0"
        };
        let deps = if id == "review" {
            "[dependencies.child]\nregistry='market'\npackage='child'\nversion='^1'\n"
        } else {
            ""
        };
        let body = if changed_server.load(Ordering::SeqCst) {
            "unexpected bytes"
        } else {
            selected
        };
        Reply::bytes(
            "application/zip",
            zip(&[
                (
                    "SKILL.md",
                    format!("---\nname: {id}\ndescription: Test skill\n---\n{body}\n").as_bytes(),
                ),
                ("skill.toml", metadata(id, selected, deps).as_bytes()),
            ]),
        )
    });
    std::fs::write(root.join("skills.toml"), format!(
        "schema_version=1\n[project]\nname='test'\n[registries.market]\nkind='agentcenter'\nurl={:?}\ntoken_env='PATH'\n[dependencies.review]\nregistry='market'\npackage='review'\nversion='^1'\n[dependencies.other]\nregistry='market'\npackage='other'\nversion='^1'\n", server.url
    )).unwrap();
    let preview = json(run(root, &["sync", "--dry-run", "--format", "json"]), 0);
    assert_eq!(preview["packages"], 3);
    assert!(!root.join("skills.lock").exists());
    assert!(!root.join(".agents/skills").exists());
    let first = json(run(root, &["sync", "--format", "json"]), 0);
    assert_eq!(first["changes"].as_array().unwrap().len(), 3);
    assert_eq!(
        json(run(root, &["verify", "--format", "json"]), 0)["lock_differs"],
        false
    );
    assert!(root.join(".agents/skills/child/SKILL.md").exists());
    let first_lock = std::fs::read(root.join("skills.lock")).unwrap();
    assert!(
        json(run(root, &["sync", "--format", "json"]), 0)["changes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    newer.store(true, Ordering::SeqCst);
    let targeted = json(
        run(root, &["sync", "review", "--dry-run", "--format", "json"]),
        0,
    );
    assert_eq!(targeted["changes"].as_array().unwrap().len(), 1);
    assert_eq!(std::fs::read(root.join("skills.lock")).unwrap(), first_lock);
    json(run(root, &["sync", "review", "--format", "json"]), 0);
    assert!(
        std::fs::read_to_string(root.join(".agents/skills/review/SKILL.md"))
            .unwrap()
            .contains("1.1.0")
    );
    assert!(
        std::fs::read_to_string(root.join(".agents/skills/child/SKILL.md"))
            .unwrap()
            .contains("1.0.0")
    );
    let before_full = std::fs::read(root.join("skills.lock")).unwrap();
    failing.store(true, Ordering::SeqCst);
    assert_eq!(
        run(root, &["sync", "--format", "json"]).status.code(),
        Some(2)
    );
    assert_eq!(
        std::fs::read(root.join("skills.lock")).unwrap(),
        before_full
    );
    failing.store(false, Ordering::SeqCst);
    let full = json(run(root, &["sync", "--format", "json"]), 0);
    assert_eq!(full["changes"].as_array().unwrap().len(), 2);
    assert_eq!(
        json(run(root, &["verify", "--format", "json"]), 0)["lock_differs"],
        false
    );
    let offline = run(root, &["sync", "--offline", "--format", "json"]);
    assert_eq!(offline.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&offline.stderr).contains("SYNC_OFFLINE"));
    let unknown = run(root, &["sync", "missing", "--format", "json"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("ALIAS"));
    let before_mismatch = std::fs::read(root.join("skills.lock")).unwrap();
    std::fs::remove_dir_all(root.join("test-home/cache")).unwrap();
    changed_content.store(true, Ordering::SeqCst);
    let mismatch = run(root, &["sync", "--format", "json"]);
    assert_eq!(mismatch.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("CONTENT_CHANGED"));
    assert_eq!(
        std::fs::read(root.join("skills.lock")).unwrap(),
        before_mismatch
    );
    changed_content.store(false, Ordering::SeqCst);
    std::fs::write(
        root.join(".agents/skills/review/SKILL.md"),
        "local modification",
    )
    .unwrap();
    let before_conflict = std::fs::read(root.join("skills.lock")).unwrap();
    let conflict = json(run(root, &["sync", "--dry-run", "--format", "json"]), 1);
    assert!(!conflict["conflicts"].as_array().unwrap().is_empty());
    assert_eq!(run(root, &["sync"]).status.code(), Some(1));
    assert_eq!(
        std::fs::read(root.join("skills.lock")).unwrap(),
        before_conflict
    );
    assert_eq!(
        std::fs::read_to_string(root.join(".agents/skills/review/SKILL.md")).unwrap(),
        "local modification"
    );
}
