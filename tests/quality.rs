mod common;
use common::*;
use skill_bom::{bom, config::Manifest, domain::*, store::Store};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syn::visit::Visit;
fn root() -> PathBuf {
    repository_root()
}
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let name = e.file_name().to_string_lossy().into_owned();
        if name == "target"
            || name == "verification"
            || name == ".git"
            || name == ".qualitygate"
            || name.starts_with("bazel-")
        {
            continue;
        }
        if e.file_type().unwrap().is_dir() {
            files(&e.path(), out);
        } else if e.path().is_file() {
            out.push(e.path());
        }
    }
}
#[test]
fn authored_files_are_bounded_and_rust_is_safe() {
    let mut all = vec![];
    files(&root(), &mut all);
    for file in all {
        let ext = file.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !["rs", "md", "toml", "yml", "yaml", "bazel", "bzl"].contains(&ext) {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.lines().count() <= 1000,
            "{} exceeds 1000 lines",
            file.display()
        );
        if ext == "rs" {
            let syntax = syn::parse_file(&text).unwrap();
            let mut visitor = UnsafeCheck::default();
            visitor.visit_file(&syntax);
            assert!(!visitor.found, "unsafe code in {}", file.display());
        }
    }
}
#[derive(Default)]
struct UnsafeCheck {
    found: bool,
}
impl<'ast> Visit<'ast> for UnsafeCheck {
    fn visit_expr_unsafe(&mut self, _: &'ast syn::ExprUnsafe) {
        self.found = true;
    }
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.found |= node.sig.unsafety.is_some();
        syn::visit::visit_item_fn(self, node);
    }
}
#[derive(Default)]
struct Imports {
    dependencies: BTreeSet<String>,
    paths: Vec<String>,
}
impl<'ast> Visit<'ast> for Imports {
    fn visit_path(&mut self, p: &'ast syn::Path) {
        let parts: Vec<_> = p.segments.iter().map(|p| p.ident.to_string()).collect();
        if parts.first().is_some_and(|p| p == "crate") && parts.len() > 1 {
            self.dependencies.insert(parts[1].clone());
        }
        self.paths.push(parts.join("::"));
        syn::visit::visit_path(self, p);
    }
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        fn walk(tree: &syn::UseTree, prefix: Vec<String>, out: &mut Imports) {
            match tree {
                syn::UseTree::Path(p) => {
                    let mut prefix = prefix;
                    prefix.push(p.ident.to_string());
                    walk(&p.tree, prefix, out);
                }
                syn::UseTree::Group(g) => {
                    for t in &g.items {
                        walk(t, prefix.clone(), out);
                    }
                }
                syn::UseTree::Name(n) => {
                    let mut path = prefix;
                    path.push(n.ident.to_string());
                    if path.first().is_some_and(|s| s == "crate") && path.len() > 1 {
                        out.dependencies.insert(path[1].clone());
                    }
                    out.paths.push(path.join("::"));
                }
                _ => (),
            }
        }
        walk(&item.tree, vec![], self);
    }
}
#[test]
fn module_graph_is_acyclic_and_io_has_owners() {
    let mut source_files = vec![];
    files(&root().join("src"), &mut source_files);
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in source_files {
        if file.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let rel = file.strip_prefix(root().join("src")).unwrap();
        let first = rel
            .components()
            .next()
            .unwrap()
            .as_os_str()
            .to_string_lossy();
        let owner = first.trim_end_matches(".rs");
        if owner == "lib" || owner == "main" || owner.ends_with("_tests") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let mut imports = Imports::default();
        imports.visit_file(&syn::parse_file(&text).unwrap());
        for dep in &imports.dependencies {
            if dep != owner {
                graph.entry(owner.into()).or_default().insert(dep.clone());
            }
        }
        for path in imports.paths {
            if owner == "domain" {
                assert!(
                    ![
                        "std::fs",
                        "std::process",
                        "reqwest",
                        "crate::env",
                        "crate::paths",
                        "crate::net",
                        "crate::process"
                    ]
                    .iter()
                    .any(|p| path.starts_with(p)),
                    "domain I/O: {path}"
                );
            }
            if path.starts_with("reqwest") {
                assert_eq!(owner, "net");
            }
            if path.starts_with("std::env") {
                assert_eq!(owner, "env");
            }
            if path.starts_with("std::process::Command") {
                assert_eq!(owner, "process");
            }
        }
        if matches!(
            owner,
            "domain" | "resolver" | "sources" | "store" | "installer" | "bom"
        ) {
            assert!(!imports.dependencies.contains("interfaces"));
        }
    }
    fn visit<'a>(
        node: &'a str,
        graph: &'a BTreeMap<String, BTreeSet<String>>,
        active: &mut BTreeSet<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) {
        if done.contains(node) {
            return;
        }
        assert!(active.insert(node), "architecture cycle at {node}");
        if let Some(edges) = graph.get(node) {
            for edge in edges {
                visit(edge, graph, active, done);
            }
        }
        active.remove(node);
        done.insert(node);
    }
    for node in graph.keys() {
        visit(node, &graph, &mut BTreeSet::new(), &mut BTreeSet::new());
    }
}
#[test]
fn docs_examples_and_build_contracts_agree() {
    Manifest::parse(include_str!("../examples/skills.toml")).unwrap();
    let _: PackageManifest = toml::from_str(include_str!("../examples/skill.toml")).unwrap();
    let requirements = include_str!("../codespec/requirements/skill-bom-cli.md");
    let tests = include_str!("../codespec/test/skill-bom-cli.md");
    for id in 1..=20 {
        assert!(requirements.contains(&format!("R{id:02}")));
        assert!(tests.contains(&format!("R{id:02}")));
    }
    let cargo: toml::Value = toml::from_str(include_str!("../Cargo.toml")).unwrap();
    assert_eq!(cargo["package"]["edition"].as_str(), Some("2024"));
    let module = include_str!("../MODULE.bazel");
    let toolchain = include_str!("../rust-toolchain.toml");
    assert!(module.contains("1.97.1") && toolchain.contains("1.97.1"));
    assert_eq!(include_str!("../.bazelversion").trim(), "9.2.0");
    let build = include_str!("../BUILD.bazel");
    let sources_build = include_str!("../src/sources/BUILD.bazel");
    for adapter in ["archive", "git", "clawhub", "agentcenter", "sources"] {
        assert!(sources_build.contains(&format!("name = \"{adapter}\"")));
    }
    assert!(!build.contains("src/**/*.rs"));
    for test in [
        "config",
        "resolver",
        "sources",
        "protocol",
        "agentcenter",
        "auth",
        "auth_protocol",
        "auth_process",
        "auth_cli",
        "auth_origins",
        "agents",
        "skills",
        "transactions",
        "cli",
        "quality",
    ] {
        assert!(build.contains(&format!("\"{test}\"")));
        let ci = include_str!("../.github/workflows/ci.yml");
        let policy = include_str!("../qualitygate.yaml");
        assert!(ci.contains(&format!("--test {test} ")));
        assert!(policy.contains(&format!("--test, {test},")));
    }
    assert!(
        root().join("MODULE.bazel.lock").is_file(),
        "Bazel module lock must be generated and checked in"
    );
}
#[test]
fn book_is_navigable_and_skill_matches_release() {
    fn lexical(path: &Path) -> PathBuf {
        let mut normalized = PathBuf::new();
        for part in path.components() {
            if part == std::path::Component::ParentDir {
                normalized.pop();
            } else if part != std::path::Component::CurDir {
                normalized.push(part.as_os_str());
            }
        }
        normalized
    }
    let root = root();
    let docs = root.join("docs").canonicalize().unwrap();
    let mut all = vec![];
    files(&docs, &mut all);
    let chapters: Vec<_> = all
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    assert!(chapters.len() >= 12, "expected a multi-chapter book");
    let book: toml::Value =
        toml::from_str(&std::fs::read_to_string(root.join("book.toml")).unwrap()).unwrap();
    assert_eq!(book["book"]["src"].as_str(), Some("docs"));
    assert_eq!(
        book["output"]["html"]["site-url"].as_str(),
        Some("/skill-bom-cli/")
    );
    let summary = std::fs::read_to_string(docs.join("SUMMARY.md")).unwrap();
    let mut listed = BTreeSet::new();
    for tail in summary.split("](").skip(1) {
        let target = tail.split_once(')').unwrap().0;
        assert!(
            listed.insert(lexical(&docs.join(target))),
            "duplicate chapter"
        );
    }
    let expected: BTreeSet<_> = chapters
        .iter()
        .filter(|path| path.file_name().unwrap() != "SUMMARY.md")
        .map(|path| lexical(path))
        .collect();
    assert_eq!(listed, expected, "mdBook must publish every chapter");
    let mut reachable = BTreeSet::new();
    let mut pending = vec![docs.join("README.md"), docs.join("SUMMARY.md")];
    while let Some(path) = pending.pop() {
        let path = lexical(&path);
        if !reachable.insert(path.clone()) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text.lines()
                .filter(|l| l.trim_start().starts_with("```"))
                .count()
                % 2,
            0,
            "unclosed code fence in {}",
            path.display()
        );
        for tail in text.split("](").skip(1) {
            let target = tail.split_once(')').unwrap().0.split('#').next().unwrap();
            if let Some(repo_path) =
                target.strip_prefix("https://github.com/coolplayagent/skill-bom-cli/blob/main/")
            {
                assert!(
                    root.join(repo_path).is_file(),
                    "broken source link {target}"
                );
                continue;
            }
            if target.is_empty() || target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            let dest = path.parent().unwrap().join(target);
            assert!(
                dest.is_file(),
                "broken book link {} from {}",
                target,
                path.display()
            );
            let resolved = lexical(&dest);
            assert!(
                resolved.starts_with(&docs),
                "book links outside docs must use a repository URL: {target}"
            );
            if resolved.starts_with(&docs) && resolved.extension().is_some_and(|e| e == "md") {
                pending.push(resolved);
            }
        }
    }
    for chapter in chapters {
        assert!(
            reachable.contains(&lexical(&chapter)),
            "unreachable chapter {}",
            chapter.display()
        );
    }
    let skill = std::fs::read_to_string(root.join("skills/skill-bom-cli/SKILL.md")).unwrap();
    let frontmatter = skill_bom::config::skill::parse(skill.as_bytes()).unwrap();
    frontmatter.matches_directory("skill-bom-cli").unwrap();
    let package: PackageManifest = toml::from_str(
        &std::fs::read_to_string(root.join("skills/skill-bom-cli/skill.toml")).unwrap(),
    )
    .unwrap();
    let cargo: toml::Value = toml::from_str(include_str!("../Cargo.toml")).unwrap();
    let version = cargo["package"]["version"].as_str().unwrap();
    assert_eq!(package.package.version.as_deref(), Some(version));
    assert_eq!(package.package.name, "skill-bom-cli");
    assert!(skill.contains(&format!("  version: \"{version}\"")));
    check_skill_links(&root.join("skills/skill-bom-cli"));
}

fn check_skill_links(skill_root: &Path) {
    let root = skill_root.canonicalize().unwrap();
    let mut all = vec![];
    files(&root, &mut all);
    // Bazel runfiles can be symlinks outside this directory. Archive identity is
    // the logical relative path, not the filesystem target of a runfile symlink.
    let inventory: BTreeSet<_> = all
        .iter()
        .map(|path| path.strip_prefix(&root).unwrap().to_path_buf())
        .collect();
    let entrypoint = std::fs::read_to_string(root.join("SKILL.md")).unwrap();
    for name in [
        "commands",
        "configuration",
        "authentication",
        "troubleshooting",
    ] {
        assert!(entrypoint.contains(&format!("references/{name}.md")));
    }
    for file in all
        .iter()
        .filter(|file| file.extension().is_some_and(|ext| ext == "md"))
    {
        let text = std::fs::read_to_string(file).unwrap();
        for tail in text.split("](").skip(1) {
            let target = tail.split_once(')').expect("closed Markdown link").0;
            let target = target.split('#').next().unwrap();
            if target.is_empty() || target.contains("://") {
                continue;
            }
            let mut destination = file
                .strip_prefix(&root)
                .unwrap()
                .parent()
                .unwrap()
                .to_path_buf();
            for component in Path::new(target).components() {
                match component {
                    std::path::Component::Normal(name) => destination.push(name),
                    std::path::Component::CurDir => (),
                    std::path::Component::ParentDir => {
                        assert!(destination.pop(), "Skill link leaves the release archive")
                    }
                    _ => panic!("Skill links must be relative to the release archive"),
                }
            }
            assert!(
                inventory.contains(&destination),
                "broken Skill link {target} from {}",
                file.display()
            );
        }
    }
}
#[cfg(target_os = "linux")]
#[test]
fn skill_release_archive_is_complete_and_reproducible() {
    use std::process::Command;
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("skill-bom");
    std::fs::write(&binary, b"stand-in executable").unwrap();
    let script = root().join("scripts/package-skill.sh");
    let source = root().join("skills/skill-bom-cli");
    let skill = temp.path().join("source");
    let mut source_files = vec![];
    files(&source, &mut source_files);
    for file in source_files {
        let destination = skill.join(file.strip_prefix(&source).unwrap());
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::copy(file, destination).unwrap();
    }
    std::fs::create_dir_all(skill.join("references/nested")).unwrap();
    std::fs::write(
        skill.join("references/nested/resource.txt"),
        b"nested resource bytes\n",
    )
    .unwrap();
    let first = temp.path().join("first.tar.gz");
    let second = temp.path().join("second.tar.gz");
    for archive in [&first, &second] {
        let result = Command::new("bash")
            .arg(&script)
            .arg(archive)
            .arg(&skill)
            .args(["Linux", "X64"])
            .arg(&binary)
            .status()
            .unwrap();
        assert!(result.success());
    }
    assert_eq!(
        std::fs::read(&first).unwrap(),
        std::fs::read(&second).unwrap()
    );
    let gz = flate2::read::GzDecoder::new(std::fs::File::open(first).unwrap());
    let mut archive = tar::Archive::new(gz);
    let contents: BTreeMap<_, _> = archive
        .entries()
        .unwrap()
        .map(|entry| {
            use std::io::Read;
            let mut entry = entry.unwrap();
            let name = entry.path().unwrap().to_string_lossy().into_owned();
            let mut bytes = vec![];
            entry.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect();
    for required in [
        "skill-bom-cli/SKILL.md",
        "skill-bom-cli/skill.toml",
        "skill-bom-cli/assets/Linux/X64/skill-bom",
        "skill-bom-cli/references/commands.md",
        "skill-bom-cli/references/configuration.md",
        "skill-bom-cli/references/authentication.md",
        "skill-bom-cli/references/troubleshooting.md",
        "skill-bom-cli/references/nested/resource.txt",
    ] {
        assert!(contents.contains_key(required), "missing {required}");
    }
    let mut references = vec![];
    files(&skill.join("references"), &mut references);
    for file in references {
        let relative = file
            .strip_prefix(&skill)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        assert_eq!(
            contents[&format!("skill-bom-cli/{relative}")],
            std::fs::read(&file).unwrap()
        );
    }
    std::fs::remove_file(skill.join("references/authentication.md")).unwrap();
    let failed = Command::new("bash")
        .arg(&script)
        .arg(temp.path().join("incomplete.tar.gz"))
        .arg(&skill)
        .args(["Linux", "X64"])
        .arg(&binary)
        .status()
        .unwrap();
    assert!(!failed.success());
}
#[test]
fn bom_checksums_unknowns_and_reference_integrity() {
    let temp = tempfile::tempdir().unwrap();
    let cache = Store::new(temp.path().join("cache"));
    let mut p = package(&cache, "example", "1.0.0");
    p.metadata.license = None;
    p.metadata.dependency_metadata = MetadataKind::Unknown;
    p.source = Source::Clawhub {
        registry: "https://clawhub.ai".into(),
        owner: "owner".into(),
        slug: "example".into(),
    };
    let lock = lock(vec![p]);
    let bom = bom::native("project", &lock, "2026-01-01T00:00:00Z".into(), None).unwrap();
    let mut spdx = bom::spdx(&bom).unwrap();
    assert_eq!(spdx["packages"][1]["licenseDeclared"], "NOASSERTION");
    assert!(spdx["packages"][1].get("checksums").is_none());
    assert_eq!(spdx["packages"][1]["filesAnalyzed"], false);
    assert!(!serde_json::to_string(&spdx).unwrap().contains("pkg:skill"));
    let text = serde_json::to_string(&bom).unwrap();
    assert!(!text.contains(temp.path().to_str().unwrap()));
    assert!(text.contains("unknown"));
    spdx["relationships"][0]["relatedSpdxElement"] = "missing".into();
    assert!(bom::validate_references(&spdx).is_err());
    let mut spdx = bom::spdx(&bom).unwrap();
    spdx["packages"][1]["SPDXID"] = "SPDXRef-Root".into();
    assert!(bom::validate_references(&spdx).is_err());
    assert!(bom::validate_references(&serde_json::json!({})).is_err());
}
