mod common;
use common::{
    http::{Reply, Server},
    *,
};
use skill_bom::domain::digest;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{
    Arc, OnceLock,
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

#[test]
fn install_deps_deploys_siblings_and_keeps_shared_pins() {
    let data = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let target = data.path().join("skills with spaces");
    let review = local_skill(&target, "review");
    let other = local_skill(&target, "other");
    let unrelated = local_skill(&target, "unrelated");
    let child = archive("tokenizer", "1.0.0");
    let child_hash = digest(&child);
    let newer = archive("parser", "2.0.0");
    let newer_hash = digest(&newer);
    let parser = Arc::new(OnceLock::<Vec<u8>>::new());
    let parser_bytes = parser.clone();
    let server = Server::new(move |path, _| match path {
        "/parser.zip" => Reply::bytes("application/zip", parser_bytes.get().unwrap().clone()),
        "/tokenizer.zip" => Reply::bytes("application/zip", child.clone()),
        "/newer.zip" => Reply::bytes("application/zip", newer.clone()),
        _ => Reply::status(404, "unexpected fixture request"),
    });
    let archive_dep = |alias: &str, file: &str, version: &str, hash: &str| {
        format!(
            "[dependencies.{alias}]\nurl='{}/{file}.zip'\nsha256='{hash}'\nversion='={version}'\n",
            server.url
        )
    };
    parser
        .set(zip(&[
            ("SKILL.md", b"---\nname: parser\ndescription: Parser\n---\n"),
            (
                "skill.toml",
                metadata(
                    "parser",
                    "1.0.0",
                    &archive_dep("tokenizer", "tokenizer", "1.0.0", &child_hash),
                )
                .as_bytes(),
            ),
        ]))
        .unwrap();
    let shared = archive_dep("parser", "parser", "1.0.0", &digest(parser.get().unwrap()));
    let review_toml = metadata("review", "1.0.0", &shared);
    std::fs::write(review.join("skill.toml"), &review_toml).unwrap();
    std::fs::write(
        other.join("skill.toml"),
        metadata("other", "1.0.0", &shared),
    )
    .unwrap();
    std::fs::write(
        cwd.path().join("sources.toml"),
        format!(
            "schema_version=1\n[project]\nname='test'\n{}",
            archive_dep("ignored", "unexpected", "1.0.0", &child_hash)
        ),
    )
    .unwrap();
    let invoke = |path: &Path, flags: &[&str]| {
        let mut args = vec![
            "install-deps",
            path.to_str().unwrap(),
            "--format",
            "json",
            "--manifest",
            "sources.toml",
            "--strict-metadata",
        ];
        args.extend(flags);
        run(cwd.path(), &args)
    };
    let preview = json(invoke(&review, &["--dry-run"]), 0);
    assert_eq!(preview["target"], target.to_str().unwrap());
    assert_eq!(preview["packages"].as_array().unwrap().len(), 2);
    assert_eq!(preview["changes"][0]["directory"], "parser");
    assert!(!target.join(".skill-bom").exists());
    assert!(!target.join("parser").exists());
    let result = json(invoke(&review, &[]), 0);
    assert_eq!(result["packages"].as_array().unwrap().len(), 2);
    assert!(target.join("parser/SKILL.md").exists());
    assert!(target.join("tokenizer/SKILL.md").exists());
    assert_eq!(
        std::fs::read_to_string(review.join("skill.toml")).unwrap(),
        review_toml
    );
    assert!(unrelated.join("SKILL.md").exists());
    assert!(!cwd.path().join("sources.lock").exists());
    let requests = server.requests.load(Ordering::SeqCst);
    let state = target.join(".skill-bom/state.json");
    let pinned = std::fs::read(&state).unwrap();
    let repeat = json(invoke(&review, &["--offline"]), 0);
    assert_eq!(repeat["packages"][0]["action"], "reuse");
    assert_eq!(std::fs::read(&state).unwrap(), pinned);
    assert_eq!(
        json(invoke(&other, &["--offline"]), 0)["changes"],
        serde_json::json!([])
    );
    assert_eq!(server.requests.load(Ordering::SeqCst), requests);
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap();
    assert_eq!(record["local_roots"].as_object().unwrap().len(), 2);

    let upgrade = archive_dep("parser", "newer", "2.0.0", &newer_hash);
    std::fs::write(
        other.join("skill.toml"),
        metadata("other", "1.0.0", &upgrade),
    )
    .unwrap();
    assert_eq!(
        json(invoke(&other, &[]), 1)["error"]["code"],
        "MANIFEST_CHANGED"
    );
    let conflict = json(invoke(&other, &["--update"]), 1);
    assert!(
        conflict["conflicts"][0]
            .as_str()
            .unwrap()
            .contains("parser")
    );
    let self_archive = archive_dep("self", "parser", "1.0.0", &digest(parser.get().unwrap()));
    std::fs::write(other.join("skill.toml"), metadata("other", "1.0.0", "")).unwrap();
    json(invoke(&other, &["--update", "--offline"]), 0);
    assert!(target.join("parser/SKILL.md").exists());
    assert!(target.join("tokenizer/SKILL.md").exists());

    let separate = data.path().join("separate");
    let parser_root = local_skill(&separate, "parser");
    std::fs::write(
        parser_root.join("skill.toml"),
        metadata("parser", "1.0.0", &self_archive),
    )
    .unwrap();
    assert_eq!(
        json(invoke(&parser_root, &["--dry-run"]), 1)["packages"][0]["action"],
        "blocked"
    );
    assert!(!separate.join(".skill-bom").exists());
    std::fs::write(target.join("parser/SKILL.md"), "changed locally").unwrap();
    assert!(
        json(invoke(&review, &["--offline"]), 1)["conflicts"][0]
            .as_str()
            .unwrap()
            .contains("modified")
    );
}

#[test]
fn install_deps_reports_declaration_scope_and_content_errors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let review = local_skill(root, "review");
    let declaration = review.join("skill.toml");
    let invoke = |flags: &[&str]| {
        let mut args = vec!["install-deps", "review", "--format", "json"];
        args.extend(flags);
        run(root, &args)
    };
    assert_eq!(json(invoke(&[]), 2)["error"]["code"], "LOCAL_DECLARATION");
    std::fs::write(&declaration, "invalid TOML").unwrap();
    assert_eq!(json(invoke(&[]), 2)["error"]["code"], "METADATA");
    std::fs::write(
        &declaration,
        metadata(
            "review",
            "1.0.0",
            "[dependencies.parser]\nregistry='unknown'\npackage='parser'\nversion='^1'\n",
        ),
    )
    .unwrap();
    let unknown = json(invoke(&[]), 2)["error"].clone();
    assert_eq!(unknown["code"], "REGISTRY");
    assert!(unknown["hint"].as_str().unwrap().contains("--manifest"));
    assert_eq!(
        json(invoke(&["--target", "other"]), 2)["error"]["code"],
        "SCOPE"
    );
    std::fs::write(&declaration, metadata("review", "1.0.0", "")).unwrap();
    assert_eq!(
        json(invoke(&["--offline", "--dry-run"]), 0)["packages"],
        serde_json::json!([])
    );
    assert!(!root.join(".skill-bom").exists());
    assert_eq!(
        json(invoke(&["--offline"]), 0)["packages"],
        serde_json::json!([])
    );
    let state = root.join(".skill-bom/state.json");
    let pinned_empty = std::fs::read(&state).unwrap();
    let installed: serde_json::Value = serde_json::from_slice(&pinned_empty).unwrap();
    assert_eq!(
        installed["local_roots"]["review"]["dependencies"],
        serde_json::json!({})
    );

    let bytes = zip(&[("SKILL.md", b"---\nname: parser\ndescription: Parser\n---\n")]);
    let sha = digest(&bytes);
    let server = Server::new(move |_, _| Reply::bytes("application/zip", bytes.clone()));
    std::fs::write(
        &declaration,
        metadata(
            "review",
            "1.0.0",
            &format!(
                "[dependencies.parser]\nurl='{}/parser.zip'\nsha256='{sha}'\nversion='=1.0.0'\n",
                server.url
            ),
        ),
    )
    .unwrap();
    assert_eq!(json(invoke(&[]), 1)["error"]["code"], "MANIFEST_CHANGED");
    assert_eq!(
        json(invoke(&["--strict-metadata", "--update"]), 1)["error"]["code"],
        "METADATA_UNKNOWN"
    );
    let unmanaged = local_skill(root, "parser");
    let conflict = json(invoke(&["--update"]), 1);
    assert!(
        conflict["conflicts"][0]
            .as_str()
            .unwrap()
            .contains("Unmanaged")
    );
    assert_eq!(std::fs::read(state).unwrap(), pinned_empty);
    std::fs::remove_dir_all(unmanaged).unwrap();
    json(invoke(&["--update"]), 0);
    assert_eq!(
        json(invoke(&["--strict-metadata", "--offline"]), 1)["error"]["code"],
        "METADATA_UNKNOWN"
    );
    let manifest = root.join("skills.toml");
    std::fs::write(&manifest, "schema_version=1\n[project]\nname='test'\n").unwrap();
    assert_eq!(
        json(run(root, &["list", "--target", ".", "--format", "json"]), 1)["error"]["code"],
        "TARGET_OWNERSHIP"
    );
    json(
        run(
            root,
            &["install", "--target", "project", "--format", "json"],
        ),
        0,
    );
    let project = local_skill(&root.join("project"), "review");
    std::fs::write(project.join("skill.toml"), metadata("review", "1.0.0", "")).unwrap();
    let args = ["install-deps", "project/review", "--format", "json"];
    assert_eq!(
        json(run(root, &args), 1)["error"]["code"],
        "TARGET_OWNERSHIP"
    );
}

#[test]
fn install_deps_backtracks_around_shared_pins_and_can_update_private_pins() {
    let fixtures = [
        ("parser", "1.0.0"),
        ("parser", "2.0.0"),
        ("composer", "1.0.0"),
        ("composer", "2.0.0"),
        ("composer", "3.0.0"),
    ]
    .map(|(slug, version)| {
        let name = if slug == "parser" || version == "3.0.0" {
            "文档解析"
        } else {
            slug
        };
        let deps = if name == "composer" {
            format!("[dependencies.parser]\nregistry='hub'\npackage='@owner/parser'\nversion='={version}'\n")
        } else {
            String::new()
        };
        let skill = format!("---\nname: {name}\ndescription: Fixture\n---\n");
        let archive = zip(&[
            ("SKILL.md", skill.as_bytes()),
            ("skill.toml", metadata(name, version, &deps).as_bytes()),
        ]);
        let dir = tempfile::tempdir().unwrap();
        skill_bom::store::extract(&archive, dir.path()).unwrap();
        let files = skill_bom::store::inventory(dir.path()).unwrap();
        (slug, version, archive, files)
    });
    let block_parser_requests = Arc::new(AtomicBool::new(false));
    let blocked = Arc::clone(&block_parser_requests);
    let server = Server::new(move |path, _| {
        let url = url::Url::parse(&format!("http://127.0.0.1{path}")).unwrap();
        let segments: Vec<_> = url.path_segments().unwrap().collect();
        let query: std::collections::BTreeMap<_, _> = url.query_pairs().collect();
        if blocked.load(Ordering::SeqCst)
            && (segments.get(3) == Some(&"parser")
                || query.get("slug").is_some_and(|slug| slug == "parser"))
        {
            return Reply::status(
                500,
                "shared parser should be resolved without a Registry request",
            );
        }
        let find = |slug: &str, version: &str| {
            fixtures
                .iter()
                .find(|(s, v, _, _)| *s == slug && *v == version)
                .unwrap()
        };
        match segments.as_slice() {
            ["api", "v1", "download"] => {
                let (_, _, archive, _) = find(&query["slug"], &query["version"]);
                Reply::bytes("application/zip", archive.clone())
            }
            ["api", "v1", "skills", slug, "versions", version] => {
                let (_, _, _, files) = find(slug, version);
                Reply::json(
                    serde_json::json!({"skill":{"slug":slug},"version":{"version":version,"files":files}}),
                )
            }
            ["api", "v1", "skills", slug, "versions"] => {
                let items: Vec<_> = fixtures
                    .iter()
                    .filter(|(s, _, _, _)| s == slug)
                    .map(|(_, version, _, _)| serde_json::json!({"version":version}))
                    .collect();
                Reply::json(serde_json::json!({"items":items,"nextCursor":null}))
            }
            ["api", "v1", "skills", slug] => Reply::json(
                serde_json::json!({"skill":{"slug":slug},"owner":{"handle":"owner"},"latestVersion":{"version":"2.0.0"}}),
            ),
            _ => Reply::status(404, "unexpected fixture request"),
        }
    });
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(
        root.join("sources.toml"),
        format!(
            "schema_version=1\n[project]\nname='test'\n[registries.hub]\nkind='clawhub'\nurl={:?}\n[skill_sources.\"文档解析\"]\nregistry='hub'\npackage='@owner/parser'\n",
            server.url
        ),
    )
    .unwrap();
    let set_parser = |skill: &Path, version: &str| {
        std::fs::write(
            skill.join("SKILL.md"),
            format!("---\nname: owner\ndescription: Fixture\nmetadata:\n  dependencies:\n    skills: [{{name: 文档解析, version: '={version}'}}]\n---\n"),
        )
        .unwrap();
    };
    let invoke = |skill: &Path, flags: &[&str], exit| {
        let mut args = vec![
            "install-deps",
            skill.to_str().unwrap(),
            "--manifest",
            "sources.toml",
            "--format",
            "json",
        ];
        args.extend(flags);
        json(run(root, &args), exit)
    };
    let shared = root.join("shared");
    let owner = local_skill(&shared, "owner");
    set_parser(&owner, "1.0.0");
    invoke(&owner, &[], 0);
    assert_eq!(
        invoke(&owner, &["--offline"], 0)["packages"][0]["directory"],
        "文档解析"
    );
    block_parser_requests.store(true, Ordering::SeqCst);
    let client = local_skill(&shared, "client");
    std::fs::write(
        client.join("skill.toml"),
        metadata(
            "client",
            "1.0.0",
            "[dependencies.composer]\nregistry='hub'\npackage='@owner/composer'\nversion='>=1'\n",
        ),
    )
    .unwrap();
    let result = invoke(&client, &[], 0);
    assert_eq!(result["changes"].as_array().unwrap().len(), 1);
    let composer = std::fs::read_to_string(shared.join("composer/skill.toml")).unwrap();
    assert!(composer.contains("version=\"1.0.0\""));
    set_parser(&owner, "2.0.0");
    let denied = invoke(&owner, &["--update"], 1);
    assert!(
        denied["conflicts"][0]
            .as_str()
            .unwrap()
            .contains("文档解析")
    );
    block_parser_requests.store(false, Ordering::SeqCst);

    let private = root.join("private");
    let owner = local_skill(&private, "owner");
    set_parser(&owner, "1.0.0");
    invoke(&owner, &[], 0);
    set_parser(&owner, "2.0.0");
    let result = invoke(&owner, &["--update"], 0);
    assert_eq!(result["packages"][0]["action"], "replace");
    let parser = private.join("文档解析/skill.toml");
    let version_two = std::fs::read_to_string(&parser).unwrap();
    assert!(version_two.contains("version=\"2.0.0\""));
    std::fs::write(
        owner.join("SKILL.md"),
        "---\nname: owner\ndescription: Fixture\nmetadata:\n  dependencies:\n    skills: []\n---\n",
    )
    .unwrap();
    assert_eq!(
        invoke(&owner, &["--update"], 0)["packages"],
        serde_json::json!([])
    );
    assert_eq!(std::fs::read_to_string(&parser).unwrap(), version_two);
    set_parser(&owner, "1.0.0");
    let result = invoke(&owner, &["--update"], 0);
    assert_eq!(result["packages"][0]["action"], "replace");
    assert!(
        std::fs::read_to_string(parser)
            .unwrap()
            .contains("version=\"1.0.0\"")
    );
}

fn run(root: &Path, args: &[&str]) -> Output {
    let binary = Path::new(env!("CARGO_BIN_EXE_skill-bom"));
    let binary = if binary.is_absolute() {
        binary.to_path_buf()
    } else {
        std::env::current_dir().unwrap().join(binary)
    };
    Command::new(binary)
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
        .env_remove("no_proxy")
        .output()
        .unwrap()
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
#[test]
fn complete_cli_archive_workflow_and_spdx_schema() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let archive = archive("example", "1.0.0");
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
    json(run(root, &["install", "--frozen", "--format", "json"]), 0);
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
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schemas/spdx-2.3.schema.json")).unwrap();
    let validator = jsonschema::JSONSchema::compile(&schema).unwrap();
    assert!(validator.is_valid(&spdx), "{spdx}");
    skill_bom::bom::validate_references(&spdx).unwrap();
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
        ("parser", "skills: [{name: tokenizer, version: '^1'}]"),
        ("summarizer", "skills: []"),
        ("tokenizer", "skills: []"),
    ]
    .map(|(name, deps)| {
        let skill = format!(
            "---\nname: {name}\ndescription: Fixture\nmetadata:\n  dependencies:\n    {deps}\n---\n"
        );
        let archive = zip(&[("SKILL.md", skill.as_bytes())]);
        let dir = tempfile::tempdir().unwrap();
        skill_bom::store::extract(&archive, dir.path()).unwrap();
        let files = skill_bom::store::inventory(dir.path()).unwrap();
        (name, archive, files)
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
    for name in ["parser", "summarizer", "tokenizer"] {
        text.push_str(&format!(
            "\n[skill_sources.{name}]\nregistry='hub'\npackage='@owner/{name}'\n"
        ));
    }
    std::fs::write(config, &text).unwrap();
    json(
        run(root, &["install", "--strict-metadata", "--format", "json"]),
        0,
    );
    let lock = skill_bom::config::read_lock(&root.join("skills.lock")).unwrap();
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
    std::fs::write(global_config.join("skills.toml"), text).unwrap();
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
