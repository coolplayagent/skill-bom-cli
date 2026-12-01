use super::{command, json, local_skill, run, validate_spdx};
use crate::common::{
    archive,
    http::{Reply, Server},
    metadata, zip,
};
use skill_bom::domain::digest;
use std::path::Path;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

#[test]
fn standalone_lock_pins_transitive_content_without_deploying() {
    let tokenizer = archive("tokenizer", "1.0.0");
    let tokenizer_hash = digest(&tokenizer);
    let parser = Arc::new(OnceLock::<Vec<u8>>::new());
    let parser_bytes = parser.clone();
    let server = Server::new(move |path, _| match path {
        "/parser.zip" => Reply::bytes("application/zip", parser_bytes.get().unwrap().clone()),
        "/tokenizer.zip" => Reply::bytes("application/zip", tokenizer.clone()),
        _ => Reply::status(404, "unexpected fixture request"),
    });
    let dependency = |name: &str, hash: &str| {
        format!(
            "[dependencies.{name}]\nurl='{}/{name}.zip'\nsha256='{hash}'\nversion='=1.0.0'\n",
            server.url
        )
    };
    parser
        .set(zip(&[
            ("SKILL.md", b"---\nname: parser\ndescription: Parser\n---\n"),
            (
                "skill.toml",
                metadata("parser", "1.0.0", &dependency("tokenizer", &tokenizer_hash)).as_bytes(),
            ),
        ]))
        .unwrap();
    let declaration = metadata(
        "review",
        "1.0.0",
        &dependency("parser", &digest(parser.get().unwrap())),
    );
    let author = tempfile::tempdir().unwrap();
    let review = local_skill(author.path(), "review");
    std::fs::write(review.join("skill.toml"), &declaration).unwrap();
    let lock_args = ["lock", "--skill", "review", "--format", "json"];
    let install_args = ["install-deps", "review", "--locked", "--format", "json"];
    assert_eq!(
        json(run(author.path(), &install_args), 1)["error"]["code"],
        "LOCK_REQUIRED"
    );
    assert_eq!(
        run(
            author.path(),
            &["install-deps", "review", "--locked", "--update"]
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(json(run(author.path(), &lock_args), 0)["packages"], 2);
    let lock_path = review.join("skill.lock");
    let original = std::fs::read(&lock_path).unwrap();
    json(run(author.path(), &lock_args), 0);
    assert_eq!(std::fs::read(&lock_path).unwrap(), original);
    assert!(!author.path().join(".skill-bom").exists());
    assert!(!author.path().join("parser").exists());
    assert!(!author.path().join("skills.lock").exists());

    let reader = tempfile::tempdir().unwrap();
    let review = local_skill(reader.path(), "review");
    let lock_path = review.join("skill.lock");
    std::fs::write(&lock_path, &original).unwrap();
    let requests = server.requests.load(Ordering::SeqCst);
    assert_standalone_bom(reader.path(), &original);
    assert_eq!(server.requests.load(Ordering::SeqCst), requests);
    assert_eq!(std::fs::read(&lock_path).unwrap(), original);
    assert!(!reader.path().join(".skill-bom").exists());
    assert!(!reader.path().join("parser").exists());

    std::fs::write(review.join("skill.toml"), metadata("review", "1.0.0", "")).unwrap();
    assert_eq!(
        json(run(reader.path(), &install_args), 1)["error"]["code"],
        "MANIFEST_CHANGED"
    );
    std::fs::write(review.join("skill.toml"), &declaration).unwrap();
    let mut tampered: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let parser_id = tampered["roots"]["parser"]["package"]
        .as_str()
        .unwrap()
        .to_owned();
    let tokenizer_id = tampered["packages"][&parser_id]["dependencies"]["tokenizer"]["package"]
        .as_str()
        .unwrap()
        .to_owned();
    tampered["packages"][&parser_id]["dependencies"] = serde_json::json!({});
    tampered["packages"]
        .as_object_mut()
        .unwrap()
        .remove(&tokenizer_id);
    std::fs::write(&lock_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
    let requests = server.requests.load(Ordering::SeqCst);
    assert_eq!(
        json(run(reader.path(), &install_args), 1)["error"]["code"],
        "LOCK_INVALID"
    );
    assert_eq!(server.requests.load(Ordering::SeqCst), requests + 1);
    assert!(!reader.path().join(".skill-bom").exists());
    assert!(!reader.path().join("parser").exists());

    std::fs::write(&lock_path, &original).unwrap();
    let mut preview_args = install_args.to_vec();
    preview_args.push("--dry-run");
    assert_eq!(
        json(run(reader.path(), &preview_args), 0)["changes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(server.requests.load(Ordering::SeqCst), requests + 2);
    assert!(!reader.path().join(".skill-bom").exists());
    assert!(!reader.path().join("parser").exists());
    let mut offline_args = install_args.to_vec();
    offline_args.push("--offline");
    json(run(reader.path(), &offline_args), 0);
    assert!(reader.path().join("parser/SKILL.md").exists());
    assert!(reader.path().join("tokenizer/SKILL.md").exists());
    let state = reader.path().join(".skill-bom/state.json");
    let installed = std::fs::read(&state).unwrap();
    assert_eq!(
        json(run(reader.path(), &offline_args), 0)["changes"],
        serde_json::json!([])
    );
    assert_eq!(std::fs::read(state).unwrap(), installed);
    assert_eq!(std::fs::read(lock_path).unwrap(), original);
    for locked in [false, true] {
        let tokenizer = reader.path().join("tokenizer");
        let entry = std::fs::read(tokenizer.join("SKILL.md")).unwrap();
        std::fs::remove_dir_all(&tokenizer).unwrap();
        let mut args = vec!["install-deps", "review", "--offline", "--format", "json"];
        if locked {
            args.push("--locked");
        }
        args.push("--dry-run");
        let preview = json(run(reader.path(), &args), 0);
        assert_eq!(preview["changes"].as_array().unwrap().len(), 1);
        assert_eq!(preview["changes"][0]["directory"], "tokenizer");
        assert_eq!(preview["changes"][0]["action"], "restore");
        assert!(!tokenizer.exists());
        args.pop();
        assert_eq!(
            json(run(reader.path(), &args), 0)["changes"],
            preview["changes"]
        );
        assert_eq!(std::fs::read(tokenizer.join("SKILL.md")).unwrap(), entry);
        assert_eq!(
            std::fs::read(reader.path().join(".skill-bom/state.json")).unwrap(),
            installed
        );
        let declaration = tokenizer.join("skill.toml");
        let bytes = std::fs::read(&declaration).unwrap();
        std::fs::remove_file(&declaration).unwrap();
        let blocked = json(run(reader.path(), &args), 1);
        assert!(
            blocked["conflicts"][0]
                .as_str()
                .unwrap()
                .contains("modified")
        );
        assert!(!declaration.exists());
        std::fs::write(declaration, bytes).unwrap();
    }
    assert_eq!(server.requests.load(Ordering::SeqCst), requests + 2);
}

fn assert_standalone_bom(root: &Path, lock_bytes: &[u8]) {
    let lock: serde_json::Value = serde_json::from_slice(lock_bytes).unwrap();
    let native = json(
        run(root, &["bom", "--skill", "review", "--format", "json"]),
        0,
    );
    assert_eq!(native["view"], "lock");
    assert_eq!(native["project"], "review");
    assert_eq!(native["roots"], lock["roots"]);
    assert_eq!(native["packages"], lock["packages"]);
    assert_eq!(native["generated_at"], "2023-11-14T22:13:20Z");
    assert_eq!(native["remote_status_refreshed"], false);
    assert!(native["verification"].is_null());

    let export_spdx = |name| {
        json(
            run(
                root,
                &[
                    "bom",
                    "--skill",
                    name,
                    "--from",
                    "lock",
                    "--format",
                    "spdx-json",
                    "--timestamp",
                    "2026-01-01T00:00:00Z",
                ],
            ),
            0,
        )
    };
    let spdx = export_spdx("review");
    validate_spdx(&spdx);
    assert_eq!(export_spdx("review"), spdx);
    let sibling = local_skill(root, "another-review");
    std::fs::write(sibling.join("skill.lock"), lock_bytes).unwrap();
    let renamed = export_spdx("another-review");
    validate_spdx(&renamed);
    assert_eq!(renamed["packages"][0]["name"], "another-review");
    assert_ne!(renamed["documentNamespace"], spdx["documentNamespace"]);
    assert_eq!(spdx["spdxVersion"], "SPDX-2.3");
    assert_eq!(spdx["creationInfo"]["created"], "2026-01-01T00:00:00Z");
    let packages = spdx["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 3);
    let package_id = |name: &str| &packages.iter().find(|p| p["name"] == name).unwrap()["SPDXID"];
    assert_eq!(package_id("review"), "SPDXRef-Root");
    let relationships = spdx["relationships"].as_array().unwrap();
    for (parent, child) in [("review", "parser"), ("parser", "tokenizer")] {
        assert!(relationships.iter().any(|edge| {
            edge["relationshipType"] == "DEPENDS_ON"
                && &edge["spdxElementId"] == package_id(parent)
                && &edge["relatedSpdxElement"] == package_id(child)
        }));
    }
}

#[test]
fn standalone_bom_rejects_invalid_scope_and_missing_or_invalid_locks() {
    let temp = tempfile::tempdir().unwrap();
    let review = local_skill(temp.path(), "review");
    let invoke = |flags: &[&str]| {
        let mut args = vec!["bom", "--skill", "review", "--format", "json"];
        args.extend_from_slice(flags);
        run(temp.path(), &args)
    };
    for flags in [
        &["--from", "installed"][..],
        &["--manifest", "project.toml"],
        &["--global"],
        &["--target", "."],
        &["--agent", "codex"],
    ] {
        assert_eq!(json(invoke(flags), 2)["error"]["code"], "SCOPE");
    }
    assert_eq!(json(invoke(&[]), 1)["error"]["code"], "LOCK_REQUIRED");
    std::fs::write(review.join("skill.lock"), "{").unwrap();
    assert_eq!(json(invoke(&[]), 2)["error"]["code"], "JSON");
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
    let cold_home = cwd.path().join("cold-home");
    let cold_reuse = command(
        cwd.path(),
        &[
            "install-deps",
            other.to_str().unwrap(),
            "--format",
            "json",
            "--manifest",
            "sources.toml",
            "--strict-metadata",
            "--offline",
        ],
    )
    .env("SKILL_BOM_HOME", &cold_home)
    .output()
    .unwrap();
    let cold_reuse = json(cold_reuse, 0);
    assert_eq!(cold_reuse["changes"], serde_json::json!([]));
    assert!(
        cold_reuse["packages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["action"] == "reuse")
    );
    assert!(!cold_home.join("cache").exists());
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
            "[dependencies.parser]\nregistry='unknown'\npackage='@team/parser'\nversion='^1'\n",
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
fn local_commands_default_to_agentcenter_without_source_configuration() {
    let temp = tempfile::tempdir().unwrap();
    let review = local_skill(temp.path(), "review");
    let offline = |args: &[&str]| {
        let mut args = args.to_vec();
        args.extend(["--offline", "--format", "json"]);
        assert_eq!(
            json(run(temp.path(), &args), 2)["error"]["code"],
            "OFFLINE_MISS"
        );
    };
    std::fs::write(
        review.join("SKILL.md"),
        "---\nname: review\ndescription: Review\nmetadata:\n  dependencies:\n    skills:\n      - {name: parser, version: '^1'}\n---\n",
    )
    .unwrap();
    offline(&["install-deps", "review"]);
    offline(&["lock", "--skill", "review", "--global"]);

    std::fs::write(
        review.join("SKILL.md"),
        "---\nname: review\ndescription: Review\n---\n",
    )
    .unwrap();
    for source in ["", "registry='unknown'\npackage='parser-id'\n"] {
        std::fs::write(
            review.join("skill.toml"),
            metadata(
                "review",
                "1.0.0",
                &format!("[dependencies.parser]\n{source}version='^1'\n"),
            ),
        )
        .unwrap();
        offline(&["install-deps", "review"]);
        offline(&["lock", "--skill", "review"]);
    }
    assert!(!review.join("skill.lock").exists());
    assert!(!temp.path().join(".skill-bom").exists());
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
    let lock = |skill: &Path| {
        json(
            run(
                root,
                &[
                    "lock",
                    "--skill",
                    skill.to_str().unwrap(),
                    "--manifest",
                    "sources.toml",
                    "--format",
                    "json",
                ],
            ),
            0,
        )
    };
    let shared = root.join("shared");
    let owner = local_skill(&shared, "owner");
    set_parser(&owner, "1.0.0");
    invoke(&owner, &[], 0);
    lock(&owner);
    assert_eq!(
        invoke(&owner, &["--locked", "--offline"], 0)["packages"][0]["directory"],
        "文档解析"
    );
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
    lock(&client);
    let pinned = skill_bom::config::read_lock(&client.join("skill.lock")).unwrap();
    assert_eq!(pinned.packages.len(), 1);
    assert_eq!(
        pinned
            .packages
            .values()
            .next()
            .unwrap()
            .candidate
            .version
            .as_deref(),
        Some("3.0.0")
    );
    let state = shared.join(".skill-bom/state.json");
    let original_state = std::fs::read(&state).unwrap();
    let requests = server.requests.load(Ordering::SeqCst);
    let conflicts = invoke(&client, &["--locked"], 1);
    assert!(
        conflicts["conflicts"][0]
            .as_str()
            .unwrap()
            .contains("文档解析")
    );
    assert_eq!(std::fs::read(state).unwrap(), original_state);
    assert_eq!(server.requests.load(Ordering::SeqCst), requests);
    block_parser_requests.store(true, Ordering::SeqCst);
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
    lock(&owner);
    let state = shared.join(".skill-bom/state.json");
    let original_state = std::fs::read(&state).unwrap();
    let requests = server.requests.load(Ordering::SeqCst);
    let denied = invoke(&owner, &["--locked"], 1);
    assert!(
        denied["conflicts"][0]
            .as_str()
            .unwrap()
            .contains("文档解析")
    );
    assert_eq!(std::fs::read(state).unwrap(), original_state);
    assert_eq!(server.requests.load(Ordering::SeqCst), requests);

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
    lock(&owner);
    let result = invoke(&owner, &["--locked", "--offline"], 0);
    assert_eq!(result["packages"][0]["action"], "replace");
    assert!(
        std::fs::read_to_string(parser)
            .unwrap()
            .contains("version=\"1.0.0\"")
    );
}
