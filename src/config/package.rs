use crate::domain::{Error, PackageManifest, Result, SCHEMA, SkillFrontmatter, fail, skill_name};
use semver::Version;

const TOML_VERSION: &str = "skill.toml [package].version";
const FRONTMATTER_VERSION: &str = "SKILL.md metadata.version";

pub struct Package {
    pub declaration: PackageManifest,
    pub version: Version,
}

pub fn parse(bytes: &[u8], skill: &SkillFrontmatter) -> Result<Package> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::new("METADATA", "skill.toml is not UTF-8", 2))?;
    let declaration: PackageManifest =
        toml::from_str(text).map_err(|e| Error::new("METADATA", e.to_string(), 2))?;
    if declaration.schema_version != SCHEMA {
        return fail("METADATA", "Unsupported skill.toml schema_version");
    }
    skill.matches_directory(&skill_name(&declaration.package.name)?)?;
    let toml = declaration
        .package
        .version
        .as_deref()
        .map(|value| version(value, TOML_VERSION))
        .transpose()?;
    let yaml = frontmatter_version(skill)?;
    if let (Some(toml), Some(yaml)) = (&toml, &yaml)
        && toml != yaml
    {
        return fail(
            "VERSION_MISMATCH",
            format!("{TOML_VERSION} and {FRONTMATTER_VERSION} declare different versions"),
        );
    }
    let version = toml.or(yaml).ok_or_else(|| {
        Error::new(
            "METADATA",
            format!("Declare a version in {FRONTMATTER_VERSION} or {TOML_VERSION}"),
            1,
        )
    })?;
    Ok(Package {
        declaration,
        version,
    })
}

impl Package {
    pub fn check_release(&self, release: Option<&str>) -> Result<()> {
        let field = if self.declaration.package.version.is_some() {
            TOML_VERSION
        } else {
            FRONTMATTER_VERSION
        };
        check_release(&self.version, release, field)
    }
}

pub fn check_frontmatter_release(skill: &SkillFrontmatter, release: Option<&str>) -> Result<()> {
    if let Some(version) = frontmatter_version(skill)? {
        check_release(&version, release, FRONTMATTER_VERSION)?;
    }
    Ok(())
}

fn frontmatter_version(skill: &SkillFrontmatter) -> Result<Option<Version>> {
    skill
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.values.get("version"))
        .map(|value| version(value.as_str().unwrap_or_default(), FRONTMATTER_VERSION))
        .transpose()
}

fn check_release(version: &Version, release: Option<&str>, field: &str) -> Result<()> {
    if let Some(release) = release
        && release.parse::<Version>().ok().as_ref() != Some(version)
    {
        return fail(
            "VERSION_MISMATCH",
            format!("{field} differs from selected release {release}"),
        );
    }
    Ok(())
}

fn version(value: &str, field: &str) -> Result<Version> {
    Version::parse(value).map_err(|_| Error::new("METADATA", format!("{field} must be SemVer"), 1))
}
