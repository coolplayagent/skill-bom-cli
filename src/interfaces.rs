use crate::domain::*;
use clap::{Parser, Subcommand, ValueEnum};
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "skill-bom",
    version,
    about = "Resolve, install and audit Skill dependencies without executing Skill content"
)]
pub struct Cli {
    #[arg(long, global = true, value_name = "PATH", conflicts_with = "global")]
    pub manifest: Option<PathBuf>,
    #[arg(long, global = true)]
    pub global: bool,
    #[arg(long, global = true, value_name = "PATH", conflicts_with = "agent")]
    pub target: Option<PathBuf>,
    /// Select an Agent discovery directory; defaults to the shared universal preset.
    #[arg(long, global = true, value_parser = ["universal", "codex", "claude-code", "cursor", "relayagent"])]
    pub agent: Option<String>,
    #[arg(long, global = true)]
    pub offline: bool,
    #[arg(long, global = true)]
    pub strict_metadata: bool,
    #[arg(long, global = true, value_enum, default_value = "text")]
    pub format: Format,
    #[command(subcommand)]
    pub command: Command,
}
#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    SpdxJson,
}
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Manage skill-bom's local accounts independently for each origin.
    Auth {
        #[command(subcommand)]
        command: AuthCommand,
    },
    /// Create a minimal skills.toml without overwriting an existing file.
    Init,
    /// Validate TOML, source combinations and root registry references.
    Validate,
    /// Resolve dependencies and write skills.lock (or a local Skill's skill.lock) without deploying.
    Lock {
        /// Resolve the dependencies of an existing local Skill.
        #[arg(long, value_name = "SKILL_DIRECTORY")]
        skill: Option<PathBuf>,
    },
    /// Update all packages or one root alias, retaining other versions when possible.
    Update { alias: Option<String> },
    /// Update allowed versions and deploy the resolved graph in one operation.
    Sync {
        alias: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Verify and deploy locked content using a recoverable transaction.
    Install {
        #[arg(long)]
        locked: bool,
        #[arg(long)]
        frozen: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Install dependencies beside an existing local Skill.
    InstallDeps {
        #[arg(value_name = "SKILL_DIRECTORY")]
        directory: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Install exact pins from the local Skill's skill.lock.
        #[arg(long, conflicts_with = "update")]
        locked: bool,
        /// Re-resolve the local declaration, preserving installed siblings.
        #[arg(long)]
        update: bool,
    },
    /// Display the locked dependency graph.
    Tree,
    /// Show root-to-package introduction paths (identity, alias or installed name).
    Why { package: String },
    /// List installation records in the current scope.
    List,
    /// Detect missing, modified and out-of-date installed content.
    Verify,
    /// Export a lock or verified installation view; no network access.
    Bom {
        /// Export a local Skill's skill.lock. Requires the lock view (the default).
        #[arg(long, value_name = "SKILL_DIRECTORY")]
        skill: Option<PathBuf>,
        #[arg(long = "from", value_enum, default_value = "lock")]
        from: BomFrom,
        #[arg(long, value_name = "RFC3339")]
        timestamp: Option<String>,
    },
    /// Export a versioned JSON Schema for tooling.
    Schema {
        #[arg(value_enum)]
        kind: SchemaKind,
    },
}
#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Log in to AgentCenter with W3, or save another origin's account and token.
    Login {
        #[arg(long, default_value = crate::auth::AGENTCENTER_ORIGIN, value_name = "URL")]
        origin: String,
        #[arg(long)]
        username: Option<String>,
        #[arg(long, conflicts_with = "token_stdin")]
        password_stdin: bool,
        #[arg(long, conflicts_with = "password_stdin")]
        token_stdin: bool,
    },
    /// Show local session metadata without validating or refreshing the token.
    Status {
        #[arg(long, conflicts_with = "all", value_name = "URL")]
        origin: Option<String>,
        #[arg(long)]
        all: bool,
    },
    /// Remove skill-bom's own saved password and token.
    Logout {
        #[arg(long, default_value = crate::auth::AGENTCENTER_ORIGIN, value_name = "URL")]
        origin: String,
    },
}

#[path = "interfaces/auth_input.rs"]
mod auth_input;
pub use auth_input::{login_input, render_status, render_statuses, token_input};
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BomFrom {
    Lock,
    Installed,
}
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SchemaKind {
    Manifest,
    Package,
    Lock,
    Bom,
    Installed,
    Error,
}
pub struct Output {
    pub value: serde_json::Value,
    pub text: Option<String>,
    pub exit_code: u8,
}
impl Output {
    pub fn json(value: impl serde::Serialize) -> Result<Self> {
        Ok(Self {
            value: serde_json::to_value(value)?,
            text: None,
            exit_code: 0,
        })
    }
}
pub fn render(output: Output, format: Format) -> Result<u8> {
    let text = if format == Format::Text {
        output
            .text
            .unwrap_or(serde_json::to_string_pretty(&output.value)?)
    } else {
        serde_json::to_string_pretty(&output.value)?
    };
    let mut stdout = std::io::stdout().lock();
    if let Err(e) = writeln!(stdout, "{text}")
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        return Err(e.into());
    }
    Ok(output.exit_code)
}
pub fn error(error: &Error, json: bool) {
    if json {
        eprintln!("{}", serde_json::json!({"error":error}));
    } else {
        eprintln!("{error}\n{}", error.hint);
        for chain in &error.chains {
            eprintln!("  {}", chain.join(" -> "));
        }
    }
}
