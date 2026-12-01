//! Source adapters implement the resolver's I/O-free provider contract.
pub use crate::agentcenter;
pub use crate::archive;
pub use crate::clawhub;
use crate::domain::*;
pub use crate::git;
use crate::{auth, config::Manifest, net::Http, paths, store};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub trait SourceProvider {
    fn candidates(&mut self, source: &Source, request: &Dependency) -> Result<Vec<Candidate>>;
    fn materialize(
        &mut self,
        source: &Source,
        candidate: &Candidate,
        request: &Dependency,
        previous: Option<&LockedPackage>,
    ) -> Result<LockedPackage>;
}
pub struct Provider<'a> {
    pub manifest: &'a Manifest,
    pub store: store::Store,
    pub http: Http,
    pub strict: bool,
    pub credentials: Box<dyn auth::CredentialProvider + 'a>,
    catalogs: BTreeMap<String, Vec<Candidate>>,
}
impl<'a> Provider<'a> {
    pub fn new(
        manifest: &'a Manifest,
        cache: std::path::PathBuf,
        offline: bool,
        strict: bool,
    ) -> Result<Self> {
        Ok(Self {
            manifest,
            store: store::Store::new(cache),
            http: Http::new(offline)?,
            strict,
            credentials: Box::new(auth::SystemProvider),
            catalogs: BTreeMap::new(),
        })
    }
    pub fn ensure(&mut self, p: &LockedPackage) -> Result<PathBuf> {
        self.ensure_skill(p).map(|(root, _)| root)
    }
    fn ensure_skill(&mut self, p: &LockedPackage) -> Result<(PathBuf, SkillFrontmatter)> {
        let root = match self.store.get(p) {
            Ok(path) => Ok(path),
            Err(e) if self.http.offline => Err(e),
            Err(_) => {
                let temp = tempfile::tempdir()?;
                let (root, actual, evidence) = self.fetch(
                    &p.source,
                    &p.candidate,
                    &p.acquisition,
                    p.evidence.archive_sha256.as_deref(),
                    temp.path(),
                )?;
                if actual != p.candidate || evidence.archive_sha256 != p.evidence.archive_sha256 {
                    return fail(
                        "CONTENT_CHANGED",
                        "Remote content differs from the locked content",
                    );
                }
                self.store.restore(&root, p)
            }
        }?;
        let skill = store::validate_skill(&root, p)?;
        if skill.dependencies().is_some() && !root.join("skill.toml").exists() {
            crate::config::package::check_frontmatter_release(
                &skill,
                p.candidate.version.as_deref(),
            )
            .map_err(|e| e.package(&p.source.id()))?;
        }
        Ok((root, skill))
    }
    pub fn ensure_lock(&mut self, lock: &Lock) -> Result<()> {
        for (id, package) in &lock.packages {
            let (_, skill) = self.ensure_skill(package)?;
            if let Some(frontmatter) = skill.dependencies() {
                for entry in &frontmatter.skills {
                    let name = skill_name(&entry.name)?;
                    let dependency = package
                        .dependencies
                        .get(&name)
                        .and_then(|edge| lock.packages.get(&edge.package))
                        .ok_or_else(|| {
                            Error::new(
                                "LOCK_INVALID",
                                format!("Lock is missing SKILL.md dependency {name}"),
                                1,
                            )
                            .package(id)
                        })?;
                    dependency.check_skill_name(&name)?;
                }
            }
        }
        Ok(())
    }

    fn fetch(
        &self,
        source: &Source,
        candidate: &Candidate,
        request: &Dependency,
        expected_archive: Option<&str>,
        dest: &Path,
    ) -> Result<(PathBuf, Candidate, Evidence)> {
        match source {
            Source::Archive { url } => {
                let (root, evidence) = archive::fetch(&self.http, url, request, dest)?;
                Ok((root, candidate.clone(), evidence))
            }
            Source::Git { repository, subdir } => {
                git::fetch(repository, subdir, candidate, dest)?;
                Ok((dest.to_path_buf(), candidate.clone(), Evidence::default()))
            }
            Source::Clawhub { .. } => clawhub::fetch_with_auth(
                &self.http,
                self.credentials.as_ref(),
                self.manifest,
                source,
                candidate,
                dest,
            ),
            Source::Agentcenter { .. } => agentcenter::fetch_with_auth(
                &self.http,
                self.credentials.as_ref(),
                self.manifest,
                source,
                candidate,
                expected_archive,
                dest,
            ),
        }
    }
}
impl SourceProvider for Provider<'_> {
    fn candidates(&mut self, source: &Source, request: &Dependency) -> Result<Vec<Candidate>> {
        if self.http.offline {
            return Err(Error::new(
                "OFFLINE_MISS",
                "No cached candidate satisfies this request",
                2,
            ));
        }
        let key = json_digest(&(source, request))?;
        if let Some(c) = self.catalogs.get(&key) {
            return Ok(c.clone());
        }
        let candidates = match source {
            Source::Archive { .. } => vec![Candidate {
                version: Some(
                    request
                        .version
                        .as_deref()
                        .unwrap_or("")
                        .trim_start_matches('=')
                        .into(),
                ),
                revision: None,
                selector: request.request(),
            }],
            Source::Git { repository, .. } => git::candidates(repository, request)?,
            Source::Clawhub { .. } => clawhub::candidates_with_auth(
                &self.http,
                self.credentials.as_ref(),
                self.manifest,
                source,
                request,
            )?,
            Source::Agentcenter { .. } => agentcenter::candidates_with_auth(
                &self.http,
                self.credentials.as_ref(),
                self.manifest,
                source,
                request,
            )?,
        };
        if candidates.len() > MAX_CANDIDATES {
            return Err(Error::new(
                "RESOURCE_LIMIT",
                "Too many candidate versions",
                2,
            ));
        }
        self.catalogs.insert(key, candidates.clone());
        Ok(candidates)
    }
    fn materialize(
        &mut self,
        source: &Source,
        candidate: &Candidate,
        request: &Dependency,
        previous: Option<&LockedPackage>,
    ) -> Result<LockedPackage> {
        if let Some(p) = previous
            && p.candidate == *candidate
            && p.source == *source
            && let Ok(root) = self.store.get(p)
        {
            let mut p = p.clone();
            p.metadata = metadata(self.manifest, source, candidate, &root, self.strict)?;
            p.directory = p.metadata.name.clone();
            p.acquisition = request.clone();
            return Ok(p);
        }
        if self.http.offline {
            return Err(
                Error::new("OFFLINE_MISS", "Package content is missing or corrupt", 2)
                    .package(&source.id()),
            );
        }
        let temp = tempfile::tempdir()?;
        let expected_archive = previous
            .filter(|p| p.candidate == *candidate)
            .and_then(|p| p.evidence.archive_sha256.as_deref());
        let (root, actual, evidence) =
            self.fetch(source, candidate, request, expected_archive, temp.path())?;
        let meta = metadata(self.manifest, source, &actual, &root, self.strict)?;
        let (hash, files) = self.store.publish(&root)?;
        let p = LockedPackage {
            source: source.clone(),
            candidate: actual,
            directory: meta.name.clone(),
            metadata: meta,
            tree_sha256: hash,
            tree_algorithm: "skill-tree-sha256-v1".into(),
            files,
            evidence,
            dependencies: BTreeMap::new(),
            acquisition: request.clone(),
        };
        if let Some(old) = previous
            && old.candidate == p.candidate
            && (old.tree_sha256 != p.tree_sha256
                || old.evidence.archive_sha256 != p.evidence.archive_sha256)
        {
            return fail(
                "CONTENT_CHANGED",
                "Immutable source changed since previous lock",
            );
        }
        Ok(p)
    }
}
pub fn metadata(
    manifest: &Manifest,
    source: &Source,
    candidate: &Candidate,
    root: &Path,
    strict: bool,
) -> Result<Metadata> {
    let skill = store::skill(root)?;
    let path = root.join("skill.toml");
    let supplements: Vec<_> = manifest
        .package_metadata
        .iter()
        .filter(|s| {
            manifest.source(&s.source).is_ok_and(|src| src == *source)
                && candidate.matches(&s.source)
        })
        .collect();
    if supplements.len() > 1 {
        return fail("METADATA", "Multiple matching supplements");
    }
    let has_frontmatter_dependencies = skill.dependencies().is_some();
    let mut meta = if path.exists() || has_frontmatter_dependencies {
        if !supplements.is_empty() {
            return fail(
                "METADATA_OVERRIDE",
                "User metadata cannot override upstream skill.toml or SKILL.md dependencies",
            );
        }
        let (package, toml_digest) = if path.exists() {
            let bytes = paths::read(&path, 1024 * 1024)?;
            let package = crate::config::package::parse(&bytes, &skill)?;
            package.check_release(candidate.version.as_deref())?;
            let metadata_digest = if package.declaration.package.version.is_some() {
                digest(&bytes)
            } else {
                json_digest(&(digest(&bytes), package.version.to_string()))?
            };
            (Some(package.declaration), Some(metadata_digest))
        } else {
            crate::config::package::check_frontmatter_release(
                &skill,
                candidate.version.as_deref(),
            )?;
            (None, None)
        };
        let dependencies = manifest
            .skill_dependencies(&skill, package.as_ref())?
            .unwrap_or_default();
        let metadata_digest = if has_frontmatter_dependencies {
            json_digest(&(toml_digest, &dependencies))?
        } else {
            toml_digest.ok_or_else(|| Error::new("METADATA", "Missing upstream declaration", 1))?
        };
        Metadata {
            name: skill.name.clone(),
            license: package
                .and_then(|p| p.package.license)
                .or_else(|| skill.license.clone()),
            description: Some(skill.description.clone()),
            dependency_metadata: MetadataKind::Upstream,
            metadata_digest: Some(metadata_digest),
            dependencies,
            diagnostics: vec![],
        }
    } else if let Some(s) = supplements.first() {
        skill.matches_directory(&skill_name(&s.name)?)?;
        Metadata {
            name: skill.name.clone(),
            license: skill.license.clone(),
            description: Some(skill.description.clone()),
            dependency_metadata: if s.complete {
                MetadataKind::UserComplete
            } else {
                MetadataKind::UserPartial
            },
            metadata_digest: Some(json_digest(s)?),
            dependencies: s.dependencies.clone(),
            diagnostics: vec![
                "Dependency metadata supplied by the root manifest maintainer".into(),
            ],
        }
    } else {
        Metadata {
            name: skill.name.clone(),
            license: skill.license.clone(),
            description: Some(skill.description.clone()),
            dependency_metadata: MetadataKind::Unknown,
            metadata_digest: None,
            dependencies: BTreeMap::new(),
            diagnostics: vec![
                "Skill dependency metadata is unknown; runtime tools are not installed".into(),
            ],
        }
    };
    if let Some(v) = skill
        .extensions
        .get("version")
        .and_then(serde_json::Value::as_str)
        && candidate
            .version
            .as_ref()
            .is_some_and(|selected| selected != v)
    {
        meta.diagnostics.push(format!(
            "SKILL.md auxiliary version {v} differs from selected release"
        ));
    }
    if strict && !meta.complete() {
        return fail(
            "METADATA_UNKNOWN",
            "Strict metadata requires a complete dependency declaration",
        );
    }
    Ok(meta)
}
