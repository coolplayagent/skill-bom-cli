mod common;
use common::*;
use skill_bom::{
    config,
    domain::*,
    installer, sources,
    store::{self, Store},
};

fn parse(header: &str) -> Result<SkillFrontmatter> {
    config::skill::parse(format!("---\n{header}\n---\nBody stays opaque.\n").as_bytes())
}

#[test]
fn yaml_fields_extensions_and_original_resources() {
    let skill = parse("name: code-review\ndescription: >-\n  Review code:\n  when asked. # literal text\nlicense: MIT\ncompatibility: Requires git\nallowed-tools: Read Bash(git:*)\nmetadata:\n  version: '1.2'\n  requires: {tools: [git], enabled: true, retries: 2, other: null}\ndisable-model-invocation: true\ncustom:\n  items: [one, two]").unwrap();
    assert_eq!(skill.description, "Review code: when asked. # literal text");
    let metadata = skill.metadata.as_ref().unwrap();
    assert_eq!(metadata.values["version"], "1.2");
    assert_eq!(
        metadata.values["requires"],
        serde_json::json!({"tools": ["git"], "enabled": true, "retries": 2, "other": null})
    );
    assert_eq!(
        serde_json::to_value(&skill).unwrap()["metadata"]["requires"],
        metadata.values["requires"]
    );
    assert_eq!(skill.extensions["custom"]["items"][1], "two");
    assert_eq!(skill.allowed_tools.as_deref(), Some("Read Bash(git:*)"));
    let s = config::skill::parse(b"---\r\nname: 'review' # comment\r\ndescription: |\r\n  First\r\n  Second\r\n---\r\n!`never run`\r\n").unwrap();
    assert_eq!(s.description, "First\nSecond\n");
    assert_eq!(
        parse("name: review\ndescription: ${HOME}")
            .unwrap()
            .description,
        "${HOME}"
    );
    assert_eq!(
        parse("name: review\ndescription: &desc Useful\ncustom: *desc")
            .unwrap()
            .extensions["custom"],
        "Useful"
    );
}

#[test]
fn malformed_fields_and_ambiguous_yaml_fail() {
    for header in [
        "name: review",
        "description: Useful",
        "name: 123\ndescription: Useful",
        "name: review\ndescription: true",
        "name: review\ndescription: null",
        "name: review\ndescription: ' '",
        "name: review\ndescription: [one]",
        "name: review\ndescription: Useful\nname: duplicate",
        "name: review\ndescription: Useful\nlicense: null",
        "name: review\ndescription: Useful\nallowed-tools: [Read]",
        "name: review\ndescription: Useful\ncompatibility: ''",
        "name: review\ndescription: !include /etc/passwd",
        "name: review\ndescription: !custom text",
        "[one, two]",
        "name: review\ndescription: 'unclosed",
        "name: review\ndescription: a: b",
        "name: review\ndescription: Useful\nmetadata: null",
        "name: review\ndescription: Useful\nmetadata: {version: 1.2}",
        "name: review\ndescription: Useful\nmetadata: {version: null}",
        "name: review\ndescription: Useful\nmetadata: {version: true}",
        "name: review\ndescription: Useful\nmetadata: {version: [1, 2]}",
        "name: review\ndescription: Useful\nmetadata: {version: {major: 1}}",
        "name: review\ndescription: Useful\nmetadata: {dependencies: null}",
        "name: review\ndescription: Useful\nmetadata: {dependencies: {}}",
        "name: review\ndescription: Useful\nmetadata: {dependencies: [[[helper, '^1']]]}",
        "name: review\ndescription: Useful\nmetadata: {dependencies: {skills: [[helper, '^1']]}}",
        "name: review\ndescription: Useful\nmetadata: {dependencies: {skills: [], scripts: []}}",
        "name: review\ndescription: Useful\nmetadata: {dependencies: {skills: [{name: helper, version: 1}]}}",
    ] {
        assert!(parse(header).is_err(), "{header}");
    }
    for bytes in [
        b"Body".as_slice(),
        b"---\nname: review\n",
        b"---not a delimiter\n---\n",
        b"\xff",
        b"---",
    ] {
        assert!(config::skill::parse(bytes).is_err());
    }
}

#[test]
fn field_boundaries_and_parser_budgets() {
    for length in [1024, 1025] {
        assert_eq!(
            parse(&format!(
                "name: review\ndescription: {}",
                "文".repeat(length)
            ))
            .is_ok(),
            length == 1024
        );
    }
    for length in [500, 501] {
        assert_eq!(
            parse(&format!(
                "name: review\ndescription: Useful\ncompatibility: {}",
                "文".repeat(length)
            ))
            .is_ok(),
            length == 500
        );
    }
    assert_eq!(
        config::skill::parse(&vec![b'a'; 1024 * 1024 + 1])
            .unwrap_err()
            .code,
        "RESOURCE_LIMIT"
    );
    assert_eq!(
        parse(&format!(
            "name: review\ndescription: {}",
            "a".repeat(64 * 1024)
        ))
        .unwrap_err()
        .code,
        "RESOURCE_LIMIT"
    );
    assert!(
        parse(&format!(
            "name: review\ndescription: Useful\nextra: {}0{}",
            "[".repeat(40),
            "]".repeat(40)
        ))
        .is_err()
    );
    assert!(
        parse(&format!(
            "name: review\ndescription: &x Useful\nextra: [{}]",
            "*x,".repeat(100)
        ))
        .is_err()
    );
    assert!(
        parse(&format!(
            "name: review\ndescription: Useful\nextra: [{}]",
            "0,".repeat(6000)
        ))
        .is_err()
    );
}

#[test]
fn standard_identity_cannot_be_overridden_by_toml_or_supplements() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("SKILL.md"),
        "---\nname: review\ndescription: Standard description\nlicense: MIT\n---\n",
    )
    .unwrap();
    let mut m = manifest();
    let d = dep("review", "=1.0.0");
    let source = m.source(&d).unwrap();
    let candidate = Candidate {
        version: Some("1.0.0".into()),
        revision: Some("a".repeat(40)),
        selector: "v1.0.0".into(),
    };
    let meta = sources::metadata(&m, &source, &candidate, tmp.path(), false).unwrap();
    assert_eq!(meta.license.as_deref(), Some("MIT"));
    assert_eq!(meta.description.as_deref(), Some("Standard description"));
    assert!(!meta.complete());
    m.package_metadata.push(config::Supplement {
        source: d,
        name: "other".into(),
        complete: true,
        dependencies: Default::default(),
    });
    assert_eq!(
        sources::metadata(&m, &source, &candidate, tmp.path(), false)
            .unwrap_err()
            .code,
        "SKILL_NAME_MISMATCH"
    );
    m.package_metadata[0].name = "review".into();
    assert!(
        sources::metadata(&m, &source, &candidate, tmp.path(), true)
            .unwrap()
            .complete()
    );
    m.package_metadata.clear();
    std::fs::write(
        tmp.path().join("skill.toml"),
        metadata("other", "1.0.0", ""),
    )
    .unwrap();
    assert_eq!(
        sources::metadata(&m, &source, &candidate, tmp.path(), false)
            .unwrap_err()
            .code,
        "SKILL_NAME_MISMATCH"
    );
    std::fs::write(tmp.path().join("skill.toml"), "schema_version=1\n[package]\nname='review'\nversion='1.0.0'\ndescription='Old description'\n").unwrap();
    let meta = sources::metadata(&m, &source, &candidate, tmp.path(), true).unwrap();
    assert_eq!(meta.description.as_deref(), Some("Standard description"));
    assert_eq!(meta.license.as_deref(), Some("MIT"));
    std::fs::write(tmp.path().join("SKILL.md"), "---\nname: review\n---\n").unwrap();
    assert!(sources::metadata(&m, &source, &candidate, tmp.path(), false).is_err());
}

#[test]
fn package_version_falls_back_to_skill_frontmatter() {
    let root = tempfile::tempdir().unwrap();
    let m = manifest();
    let source = m.source(&dep("review", "=1.2.3")).unwrap();
    let candidate = Candidate {
        version: Some("1.2.3".into()),
        revision: None,
        selector: "1.2.3".into(),
    };
    for (yaml, toml, expected_error) in [
        (Some("1.2.3"), None, None),
        (None, Some("1.2.3"), None),
        (Some("1.2.3"), Some("1.2.3"), None),
        (Some("1.2.3"), Some("2.0.0"), Some("VERSION_MISMATCH")),
        (Some("2.0.0"), None, Some("VERSION_MISMATCH")),
        (Some("1.2"), Some("1.2.3"), Some("METADATA")),
        (Some("1.2.3"), Some("1.2"), Some("METADATA")),
        (None, None, Some("METADATA")),
    ] {
        let yaml = yaml.map_or_else(String::new, |v| format!("metadata: {{version: '{v}'}}\n"));
        let toml = toml.map_or_else(String::new, |v| format!("version='{v}'\n"));
        std::fs::write(
            root.path().join("SKILL.md"),
            format!("---\nname: review\ndescription: Review code\n{yaml}---\n"),
        )
        .unwrap();
        std::fs::write(root.path().join("skill.toml"), format!("schema_version=1\n[package]\nname='review'\n{toml}\n[dependencies.helper]\ngit='https://example.com/helper.git'\nversion='^1'\n")).unwrap();
        match expected_error {
            Some(code) => assert_eq!(
                sources::metadata(&m, &source, &candidate, root.path(), true)
                    .unwrap_err()
                    .code,
                code
            ),
            None => assert!(
                sources::metadata(&m, &source, &candidate, root.path(), true)
                    .unwrap()
                    .dependencies
                    .contains_key("helper")
            ),
        }
    }
}

#[test]
fn frontmatter_only_package_checks_its_optional_version() {
    let root = tempfile::tempdir().unwrap();
    let m = manifest();
    let source = m.source(&dep("review", "=1.2.3")).unwrap();
    let mut candidate = Candidate {
        version: Some("1.2.3".into()),
        revision: Some("a".repeat(40)),
        selector: "release".into(),
    };
    for (release, version, error) in [
        (Some("1.2.3"), "", None),
        (Some("1.2.3"), "  version: '1.2.3'\n", None),
        (
            Some("1.2.3"),
            "  version: '2.0.0'\n",
            Some("VERSION_MISMATCH"),
        ),
        (Some("1.2.3"), "  version: '1.2'\n", Some("METADATA")),
        (Some("1.2.3"), "  version: 1.2\n", Some("SKILL_FORMAT")),
        (None, "  version: '1.2.3'\n", None),
        (None, "  version: 'invalid'\n", Some("METADATA")),
    ] {
        candidate.version = release.map(str::to_owned);
        std::fs::write(
            root.path().join("SKILL.md"),
            format!("---\nname: review\ndescription: Review code\nmetadata:\n{version}  dependencies: {{skills: []}}\n---\n"),
        )
        .unwrap();
        let metadata = sources::metadata(&m, &source, &candidate, root.path(), true);
        if let Some(code) = error {
            assert_eq!(metadata.unwrap_err().code, code);
        } else {
            assert_eq!(
                metadata.unwrap().dependency_metadata,
                MetadataKind::Upstream
            );
        }
    }
}

#[test]
fn frontmatter_dependency_mapping_and_dual_declarations() {
    let m = config::Manifest::parse(
        "schema_version=1\n[project]\nname='example'\n[registries.hub]\nkind='clawhub'\nurl='https://example.org'\n[skill_sources.helper]\nregistry='hub'\npackage='@team/helper'\n",
    )
    .unwrap();
    let header = "name: review\ndescription: Review code\nmetadata:\n  version: '1.2.3'\n  dependencies:\n    skills:";
    let yaml = parse(&format!(
        "{header}\n      - {{name: helper, version: '^1'}}"
    ))
    .unwrap();
    let package = config::package::parse(
        b"schema_version=1\n[package]\nname='review'\n[dependencies.helper]\nregistry='hub'\npackage='@team/helper'\nversion='^1'\n",
        &yaml,
    )
    .unwrap();
    let deps = m
        .skill_dependencies(&yaml, Some(&package.declaration))
        .unwrap()
        .unwrap();
    assert_eq!(deps["helper"].package.as_deref(), Some("@team/helper"));
    assert_eq!(
        deps["helper"].expected_skill_name.as_deref(),
        Some("helper")
    );
    let mut declaration = package.declaration.clone();
    declaration.dependencies.get_mut("helper").unwrap().version = Some(">=1.0.0, <2.0.0".into());
    let reordered = parse(&format!(
        "{header}\n      - {{name: helper, version: '<2.0.0, >=1.0.0'}}",
    ))
    .unwrap();
    assert!(m.skill_dependencies(&reordered, Some(&declaration)).is_ok());
    let legacy =
        parse("name: review\ndescription: Review\nmetadata: {dependencies: 'find assistance'}")
            .unwrap();
    assert_eq!(
        serde_json::to_value(&legacy).unwrap()["metadata"]["dependencies"],
        "find assistance"
    );
    assert!(m.skill_dependencies(&legacy, None).unwrap().is_none());
    assert_eq!(
        m.skill_dependencies(&legacy, Some(&declaration))
            .unwrap()
            .unwrap(),
        declaration.dependencies,
    );
    let empty = parse(&format!("{header} []")).unwrap();
    assert!(
        m.skill_dependencies(&empty, None)
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        m.skill_dependencies(&empty, Some(&package.declaration))
            .unwrap_err()
            .code,
        "DEPENDENCY_DECLARATION_CONFLICT"
    );
    for (entries, code) in [
        ("- {name: missing, version: '^1'}", "SKILL_SOURCE"),
        ("- {name: HELPER, version: '^1'}", "SKILL_FORMAT"),
        ("- {name: helper, version: bad}", "VERSION"),
        (
            "- {name: helper, version: '^1'}\n      - {name: helper, version: '^2'}",
            "SKILL_DEPENDENCY",
        ),
    ] {
        let skill = parse(&format!("{header}\n      {entries}")).unwrap();
        assert_eq!(m.skill_dependencies(&skill, None).unwrap_err().code, code);
    }
    assert!(
        m.skill_dependencies(&parse("name: review\ndescription: Review").unwrap(), None)
            .unwrap()
            .is_none()
    );
}

#[test]
fn local_dependencies_keep_declared_sources_and_default_to_official_agentcenter() {
    let configured = "schema_version=1\n[project]\nname='example'\n[registries.hub]\nkind='clawhub'\nurl='https://example.org'\n[skill_sources.mapped]\nregistry='hub'\npackage='@team/mapped'\n";
    let mut m = config::Manifest::parse(configured).unwrap();
    let digest = m.digest().unwrap();
    m.enable_local_skill_sources();
    assert_eq!(m.digest().unwrap(), digest);

    let frontmatter = |name| {
        parse(&format!(
            "name: review\ndescription: Review\nmetadata:\n  version: '1.2.3'\n  dependencies:\n    skills: [{{name: {name}, version: '^1'}}]"
        ))
        .unwrap()
    };
    let versioned = frontmatter("helper");
    for (declaration, package_id) in [
        ("", "helper"),
        ("package='stable-id'\n", "stable-id"),
        ("registry='unknown'\npackage='stable-id'\n", "stable-id"),
    ] {
        let toml = format!(
            "schema_version=1\n[package]\nname='review'\n[dependencies.helper]\n{declaration}version='^1'\n"
        );
        let package = config::package::parse(toml.as_bytes(), &versioned).unwrap();
        let toml_only = parse("name: review\ndescription: Review").unwrap();
        for (skill, declared) in [
            (&versioned, Some(&package.declaration)),
            (&toml_only, Some(&package.declaration)),
        ] {
            let deps = m.skill_dependencies(skill, declared).unwrap().unwrap();
            assert_eq!(
                m.source(&deps["helper"]).unwrap(),
                Source::Agentcenter {
                    registry: auth::AGENTCENTER_ORIGIN.into(),
                    skill_id: package_id.into(),
                    subdir: String::new(),
                }
            );
        }
    }
    let deps = m.skill_dependencies(&versioned, None).unwrap().unwrap();
    assert_eq!(
        deps["helper"].expected_skill_name.as_deref(),
        Some("helper")
    );
    assert_eq!(
        m.source(&deps["helper"]).unwrap().location(),
        auth::AGENTCENTER_ORIGIN,
    );
    let deps = m
        .skill_dependencies(&frontmatter("mapped"), None)
        .unwrap()
        .unwrap();
    assert!(matches!(
        m.source(&deps["mapped"]).unwrap(),
        Source::Clawhub { .. }
    ));
    let unmapped = config::package::parse(
        b"schema_version=1\n[package]\nname='review'\n[dependencies.mapped]\nversion='^1'\n",
        &frontmatter("mapped"),
    )
    .unwrap();
    let unrelated = parse("name: review\ndescription: Review").unwrap();
    let deps = m
        .skill_dependencies(&unrelated, Some(&unmapped.declaration))
        .unwrap()
        .unwrap();
    assert!(matches!(
        m.source(&deps["mapped"]).unwrap(),
        Source::Clawhub { .. }
    ));
    assert_eq!(
        m.skill_dependencies(&frontmatter("解析"), None)
            .unwrap_err()
            .code,
        "SKILL_SOURCE"
    );
}

#[test]
fn old_cache_and_installed_records_are_auditable_but_not_redeployable() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = Store::new(tmp.path().join("cache"));
    let mut old = package(&cache, "review", "1.0.0");
    let raw = tempfile::tempdir().unwrap();
    std::fs::write(
        raw.path().join("SKILL.md"),
        "---\nname: review\n---\nlegacy",
    )
    .unwrap();
    (old.tree_sha256, old.files) = cache.publish(raw.path()).unwrap();
    let m = manifest();
    for offline in [true, false] {
        let mut provider = sources::Provider::new(&m, cache.root.clone(), offline, false).unwrap();
        assert_eq!(provider.ensure(&old).unwrap_err().code, "SKILL_FORMAT");
    }
    let old_lock = lock(vec![old.clone()]);
    old_lock.validate().unwrap();
    let target = tmp.path().join("target");
    let guard = installer::acquire(&target, "owner").unwrap();
    store::copy_tree(
        &cache.get(&old).unwrap(),
        &target.join("review"),
        &old.files,
    )
    .unwrap();
    let state = installer::Installed {
        schema_version: SCHEMA,
        owner: "owner".into(),
        lock_digest: json_digest(&old_lock).unwrap(),
        lock: old_lock.clone(),
        local_roots: Default::default(),
    };
    std::fs::write(
        target.join(".skill-bom/state.json"),
        serde_json::to_vec(&state).unwrap(),
    )
    .unwrap();
    assert!(installer::read(&target, "owner").unwrap().is_some());
    assert!(
        !installer::verify(&target, &state, &old_lock)
            .unwrap()
            .clean()
    );
    assert!(installer::deploy(&target, "owner", &old_lock, &cache, &guard).is_err());
    let next = lock(vec![package(&cache, "review", "1.1.0")]);
    assert!(
        installer::plan(&target, "owner", &next)
            .unwrap()
            .conflicts
            .is_empty()
    );
    installer::deploy(&target, "owner", &next, &cache, &guard).unwrap();
    let current = installer::read(&target, "owner").unwrap().unwrap();
    assert!(installer::verify(&target, &current, &next).unwrap().clean());
}

#[test]
fn exact_entrypoint_and_deployment_name_are_required() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["skill.md", "skills.md"] {
        std::fs::write(
            tmp.path().join(name),
            "---\nname: review\ndescription: Useful\n---\n",
        )
        .unwrap();
        assert_eq!(
            store::skill(tmp.path()).unwrap_err().code,
            "SKILL_ENTRYPOINT"
        );
        std::fs::remove_file(tmp.path().join(name)).unwrap();
    }
    std::fs::create_dir(tmp.path().join("SKILL.md")).unwrap();
    assert_eq!(
        store::skill(tmp.path()).unwrap_err().code,
        "SKILL_ENTRYPOINT"
    );
    std::fs::remove_dir(tmp.path().join("SKILL.md")).unwrap();
    std::fs::write(
        tmp.path().join("SKILL.md"),
        "---\nname: review\ndescription: Useful\n---\n",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("skills.md"),
        "An ordinary supplementary document",
    )
    .unwrap();
    assert_eq!(store::skill(tmp.path()).unwrap().name, "review");
    let cache = Store::new(tmp.path().join("cache"));
    let mut p = package(&cache, "review", "1.0.0");
    p.directory = "alias".into();
    assert_eq!(
        store::validate_skill(&cache.get(&p).unwrap(), &p)
            .unwrap_err()
            .code,
        "SKILL_NAME_MISMATCH"
    );
    p.directory = "review".into();
    p.metadata.name = "alias".into();
    assert!(store::validate_skill(&cache.get(&p).unwrap(), &p).is_err());
}
