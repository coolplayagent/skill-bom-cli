use super::Manifest;
use crate::domain::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillSource {
    pub registry: String,
    pub package: String,
    pub subdir: Option<String>,
}

impl SkillSource {
    fn dependency(&self, version: String) -> Dependency {
        Dependency {
            registry: Some(self.registry.clone()),
            package: Some(self.package.as_str().into()),
            subdir: self.subdir.clone(),
            version: Some(version),
            ..Dependency::default()
        }
    }
}

impl Manifest {
    pub(super) fn validate_skill_sources(&self) -> Result<()> {
        if self.skill_sources.len() > MAX_PACKAGES {
            return fail("RESOURCE_LIMIT", "Too many skill_sources mappings");
        }
        for (name, mapping) in &self.skill_sources {
            if skill_name(name)? != *name {
                return fail(
                    "CONFIG",
                    format!("Use the canonical name in skill_sources.{name}"),
                );
            }
            self.source(&mapping.dependency("*".into()))
                .map_err(|e| e.hint(&format!("Check skill_sources.{name} in skills.toml.")))?;
        }
        Ok(())
    }

    pub fn skill_dependencies(
        &self,
        skill: &SkillFrontmatter,
        package: Option<&PackageManifest>,
    ) -> Result<Option<BTreeMap<String, Dependency>>> {
        let package_dependencies = package.map(|p| self.package_dependencies(p));
        let Some(frontmatter) = skill.dependencies() else {
            return package_dependencies
                .map(|deps| {
                    self.validate_deps(&deps)?;
                    Ok(deps)
                })
                .transpose();
        };
        if frontmatter.skills.len() > MAX_PACKAGES {
            return fail("RESOURCE_LIMIT", "Too many SKILL.md dependencies");
        }
        let mut dependencies = BTreeMap::new();
        for (index, entry) in frontmatter.skills.iter().enumerate() {
            let field = format!("SKILL.md metadata.dependencies.skills[{index}]");
            let name =
                skill_name(&entry.name).map_err(|e| e.hint(&format!("Check {field}.name.")))?;
            let source = if let Some(mapping) = self.skill_sources.get(&name) {
                mapping.dependency(entry.version.clone())
            } else if self.local_skill_sources {
                if let Some(dependency) = package_dependencies
                    .as_ref()
                    .and_then(|deps| deps.get(&name))
                {
                    self.source(dependency)?;
                    if !equivalent_constraints(dependency.version.as_deref(), Some(&entry.version))
                    {
                        return dependency_conflict();
                    }
                    dependency.clone()
                } else if safe_name(&name) {
                    Dependency {
                        package: Some(name.as_str().into()),
                        version: Some(entry.version.clone()),
                        ..Dependency::default()
                    }
                } else {
                    return Err(missing_source(&field, &name));
                }
            } else {
                return Err(missing_source(&field, &name));
            };
            let dependency = Dependency {
                expected_skill_name: Some(name.clone()),
                ..source
            };
            self.source(&dependency)
                .map_err(|e| e.hint(&format!("Check {field} and skill_sources.{name}.")))?;
            if dependencies.insert(name.clone(), dependency).is_some() {
                return fail("SKILL_DEPENDENCY", format!("{field} repeats {name}"));
            }
        }
        if let Some(package_dependencies) = package_dependencies
            && !package_dependencies.is_empty()
        {
            self.validate_deps(&package_dependencies)?;
            let mut agrees = package_dependencies.len() == dependencies.len();
            for (name, d) in &package_dependencies {
                agrees &= dependencies.get(name).is_some_and(|other| {
                    self.source(d).ok() == self.source(other).ok()
                        && equivalent_constraints(d.version.as_deref(), other.version.as_deref())
                });
            }
            if !agrees {
                return dependency_conflict();
            }
        }
        Ok(Some(dependencies))
    }

    fn package_dependencies(&self, package: &PackageManifest) -> BTreeMap<String, Dependency> {
        let mut dependencies = package.dependencies.clone();
        if self.local_skill_sources {
            for (name, dependency) in &mut dependencies {
                if dependency.git.is_none()
                    && dependency.url.is_none()
                    && dependency.registry.is_none()
                    && dependency.package.is_none()
                {
                    if let Some(mapping) = self.skill_sources.get(name) {
                        dependency.registry = Some(mapping.registry.clone());
                        dependency.package = Some(mapping.package.as_str().into());
                        if dependency.subdir.is_none() {
                            dependency.subdir = mapping.subdir.clone();
                        }
                    } else {
                        dependency.package = Some(name.as_str().into());
                    }
                }
            }
        }
        dependencies
    }
}

fn missing_source(field: &str, name: &str) -> Error {
    Error::new(
        "SKILL_SOURCE",
        format!("{field} has no source for {name}"),
        2,
    )
    .hint(&format!(
        "Declare [skill_sources.{name}] with a registry alias and package in skills.toml."
    ))
}

fn dependency_conflict<T>() -> Result<T> {
    fail(
        "DEPENDENCY_DECLARATION_CONFLICT",
        "skill.toml [dependencies] and SKILL.md metadata.dependencies.skills disagree",
    )
}

fn equivalent_constraints(left: Option<&str>, right: Option<&str>) -> bool {
    let parse = |value: &str| value.parse::<semver::VersionReq>().ok();
    let (Some(left), Some(right)) = (left.and_then(parse), right.and_then(parse)) else {
        return false;
    };
    left.comparators
        .iter()
        .all(|c| right.comparators.contains(c))
        && right
            .comparators
            .iter()
            .all(|c| left.comparators.contains(c))
}
