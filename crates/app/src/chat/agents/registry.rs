//! The public registry of the Agent Client Protocol: the agents that speak
//! it, each with its version and how it is had on each computer. Read here,
//! with nothing fetched: [`super::install`] fetches it and installs what it
//! says.
//!
//! The registry is one JSON file
//! (`cdn.agentclientprotocol.com/registry/v1/latest/registry.json`). Each
//! agent in it has an id, a name, a version and its distributions: a
//! program for each platform, in an archive to unpack, most with the
//! SHA-256 of the archive, or a package of npm's that `npx` would run, or
//! both. The chat's agents are found in it by their id there (see
//! [`registry_id`]). A program built for this computer is taken over a
//! package, which needs Node.js; a package is taken when there is no
//! program for it, as for Gemini CLI and Codex, or for Claude Code's
//! adapter on Windows.
//!
//! What it says is not trusted further than it has to be: a version that
//! couldn't be a folder's name is refused, and so are a program's path
//! that leads out of its folder (by [`super::install`]) and a checksum
//! that isn't one.

use super::AgentKind;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Where the registry is.
pub const URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";

/// The registry, as far as the chat reads it. What else it says is let be:
/// a newer registry may say more.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Registry {
    /// The version of the registry's format.
    #[serde(default)]
    pub version: String,
    pub agents: Vec<Entry>,
}

/// An agent of the registry.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// Its version, the newest the registry knows.
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub distribution: Distributions,
}

/// The ways an agent is had.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Distributions {
    /// Its program built for each platform, by the platform's key (see
    /// [`platform`]).
    #[serde(default)]
    pub binary: BTreeMap<String, Target>,
    /// Its package of npm's.
    #[serde(default)]
    pub npx: Option<Package>,
}

/// An agent's program built for one platform.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Target {
    /// Where the archive that holds it is.
    pub archive: String,
    /// The program, in the archive, written from the archive's root:
    /// `./opencode`, or `./dist-package\cursor-agent.cmd` on Windows.
    pub cmd: String,
    /// The arguments it speaks the protocol with.
    #[serde(default)]
    pub args: Vec<String>,
    /// What it finds in its environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// The SHA-256 of the archive, in hexadecimal, when the registry has
    /// it.
    #[serde(default)]
    pub sha256: Option<String>,
}

/// An agent's package of npm's.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Package {
    /// The package, with its version: `@google/gemini-cli@0.74.1`.
    pub package: String,
    /// The arguments its program speaks the protocol with.
    #[serde(default)]
    pub args: Vec<String>,
    /// What its program finds in its environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// How an agent is had on this computer: what [`super::install`] does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Distribution {
    /// Its program, in an archive to download and unpack.
    Binary {
        version: String,
        archive_url: String,
        /// The program in the archive, from its root, in parts: never one
        /// that goes up or starts at a root.
        cmd: Vec<String>,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        /// The SHA-256 of the archive, in lower-case hexadecimal. Cursor's
        /// has none.
        sha256: Option<String>,
    },
    /// Its package of npm's, installed with npm.
    Npm {
        version: String,
        /// The package, with its version, as npm takes it.
        package: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
    },
}

impl Distribution {
    /// The version it installs.
    pub fn version(&self) -> &str {
        match self {
            Distribution::Binary { version, .. } | Distribution::Npm { version, .. } => version,
        }
    }
}

/// The registry in `text`, or why it couldn't be read, in a sentence for
/// the user.
pub fn parse(text: &[u8]) -> Result<Registry, String> {
    serde_json::from_slice(text).map_err(|error| {
        log::warn!("agents: the registry couldn't be read: {error}");
        "The list of agents couldn't be read.".to_string()
    })
}

/// The id of `kind` in the registry.
pub fn registry_id(kind: AgentKind) -> &'static str {
    match kind {
        // Claude Code through its adapter, which brings its own copy of
        // the Claude CLI.
        AgentKind::ClaudeCode => "claude-acp",
        AgentKind::Gemini => "gemini",
        AgentKind::OpenCode => "opencode",
        AgentKind::Codex => "codex-acp",
    }
}

/// The key of this computer's platform in the registry, `darwin-aarch64`
/// and the like: none on a system or a processor it has no key for.
pub fn platform() -> Option<&'static str> {
    platform_of(
        std::env::consts::OS,
        std::env::consts::ARCH,
        cfg!(target_env = "musl"),
    )
}

/// The key of the platform of the system `os` and the processor `arch`, as
/// Rust names them, its C library musl's when `musl`.
fn platform_of(os: &str, arch: &str, musl: bool) -> Option<&'static str> {
    Some(match (os, arch, musl) {
        ("macos", "aarch64", _) => "darwin-aarch64",
        ("macos", "x86_64", _) => "darwin-x86_64",
        ("linux", "aarch64", false) => "linux-aarch64",
        ("linux", "x86_64", false) => "linux-x86_64",
        ("linux", "aarch64", true) => "linux-aarch64-musl",
        ("linux", "x86_64", true) => "linux-x86_64-musl",
        ("windows", "aarch64", _) => "windows-aarch64",
        ("windows", "x86_64", _) => "windows-x86_64",
        _ => return None,
    })
}

impl Registry {
    /// The agent of id `id`.
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.agents.iter().find(|entry| entry.id == id)
    }

    /// How `kind` is had on the platform of key `platform`: its program
    /// built for it, or else its package. Why it can't be, in a sentence
    /// for the user.
    pub fn distribution(&self, kind: AgentKind, platform: &str) -> Result<Distribution, String> {
        self.distribution_of(registry_id(kind), kind.name(), platform)
    }

    /// The program of the agent the registry calls `id`, named `name` to
    /// the user, for this computer's `platform`.
    fn distribution_of(
        &self,
        id: &str,
        name: &str,
        platform: &str,
    ) -> Result<Distribution, String> {
        let entry = self
            .entry(id)
            .ok_or_else(|| format!("{name} isn't in the list of agents."))?;
        let unusable = || {
            log::warn!(
                "agents: the registry's {} {} can't be installed",
                entry.id,
                entry.version
            );
            format!("{} can't be installed from the list of agents.", name)
        };
        if !is_version(&entry.version) {
            return Err(unusable());
        }
        let version = entry.version.clone();
        if let Some(target) = entry.distribution.binary.get(platform) {
            let cmd = parts_of(&target.cmd)
                .filter(|cmd| !cmd.is_empty())
                .ok_or_else(unusable)?;
            let sha256 = match &target.sha256 {
                Some(sha256) => Some(checksum(sha256).ok_or_else(unusable)?),
                None => None,
            };
            if !target.archive.starts_with("https://") {
                return Err(unusable());
            }
            return Ok(Distribution::Binary {
                version,
                archive_url: target.archive.clone(),
                cmd,
                args: target.args.clone(),
                env: target.env.clone(),
                sha256,
            });
        }
        if let Some(package) = &entry.distribution.npx {
            // An option, or anything else npm would take as more than a
            // package's name, is not passed to it.
            if package.package.is_empty() || package.package.starts_with('-') {
                return Err(unusable());
            }
            return Ok(Distribution::Npm {
                version,
                package: package.package.clone(),
                args: package.args.clone(),
                env: package.env.clone(),
            });
        }
        Err(format!(
            "{} can't be installed on this computer from the list of agents.",
            name
        ))
    }
}

/// Whether `version` can be the name of a folder on every system: letters,
/// digits, and `.`, `-`, `+`, `_` between them.
fn is_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && !version.starts_with('.')
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
}

/// `sha256` in lower case, when it is one: 64 hexadecimal digits.
fn checksum(sha256: &str) -> Option<String> {
    (sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| sha256.to_ascii_lowercase())
}

/// The parts of a path in an archive, written with `/` or `\`, or none
/// when it would lead out of the archive's folder: one that starts at a
/// root or a drive, or goes up. The archive's folder itself has none.
pub(super) fn parts_of(path: &str) -> Option<Vec<String>> {
    if path.starts_with(['/', '\\']) || path.contains(':') {
        return None;
    }
    let mut parts = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            part => parts.push(part.to_string()),
        }
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entries of the registry as it was on 2026-12-21, cut down to the
    /// chat's agents and to a few platforms each, and one more that asks
    /// for an environment.
    const RECORDED: &str = r#"{
  "version": "1.0.0",
  "agents": [
    {
      "id": "auggie",
      "name": "Auggie CLI",
      "version": "1.3.1",
      "distribution": {
        "npx": {
          "package": "@augmentcode/auggie@1.3.1",
          "args": ["--acp"],
          "env": { "AUGMENT_DISABLE_AUTO_UPDATE": "1" }
        }
      }
    },
    {
      "id": "claude-acp",
      "name": "Claude Agent",
      "version": "0.118.1",
      "description": "ACP wrapper for Anthropic's Claude",
      "repository": "https://github.com/agentclientprotocol/claude-agent-acp",
      "authors": ["Anthropic", "Zed Industries", "JetBrains"],
      "license": "proprietary",
      "distribution": {
        "binary": {
          "darwin-aarch64": {
            "archive": "https://github.com/agentclientprotocol/claude-agent-acp/releases/download/v0.118.1/claude-agent-acp-darwin-arm64.zip",
            "cmd": "./claude-agent-acp",
            "sha256": "70b58429c886114e06c808ae7f3fa5367999920d2859eceaff6321aa431cabf0"
          },
          "linux-x86_64-musl": {
            "archive": "https://github.com/agentclientprotocol/claude-agent-acp/releases/download/v0.118.1/claude-agent-acp-linux-x64-musl.tar.gz",
            "cmd": "./claude-agent-acp",
            "sha256": "a8da9bcf2ef1d717641e1f81a1a5b68747affe0fa0c4271a2a14eed629fd833c"
          }
        },
        "npx": { "package": "@agentclientprotocol/claude-agent-acp@0.118.1" }
      },
      "icon": "https://cdn.agentclientprotocol.com/registry/v1/latest/claude-acp.svg"
    },
    {
      "id": "codex-acp",
      "name": "Codex",
      "version": "2.16.1",
      "distribution": {
        "npx": { "package": "@agentclientprotocol/codex-acp@2.16.1" }
      }
    },
    {
      "id": "cursor",
      "name": "Cursor",
      "version": "2026.12.15",
      "distribution": {
        "binary": {
          "darwin-aarch64": {
            "archive": "https://downloads.cursor.com/lab/2026.12.15-99da7c2/darwin/arm64/agent-cli-package.tar.gz",
            "cmd": "./dist-package/cursor-agent",
            "args": ["acp"]
          },
          "windows-x86_64": {
            "archive": "https://downloads.cursor.com/lab/2026.12.15-99da7c2/windows/x64/agent-cli-package.zip",
            "cmd": "./dist-package\\cursor-agent.cmd",
            "args": ["acp"]
          }
        }
      }
    },
    {
      "id": "gemini",
      "name": "Gemini CLI",
      "version": "0.74.1",
      "distribution": {
        "npx": { "package": "@google/gemini-cli@0.74.1", "args": ["--acp"] }
      }
    },
    {
      "id": "opencode",
      "name": "OpenCode",
      "version": "2.6.6",
      "distribution": {
        "binary": {
          "darwin-aarch64": {
            "archive": "https://github.com/anomalyco/opencode/releases/download/v2.6.6/opencode-darwin-arm64.zip",
            "cmd": "./opencode",
            "args": ["acp"],
            "sha256": "BB743972E90A818371C432E7076646B7FB2872B94C8B3EBD31717DE4C636253D"
          },
          "windows-x86_64": {
            "archive": "https://github.com/anomalyco/opencode/releases/download/v2.6.6/opencode-windows-x64.zip",
            "cmd": "./opencode.exe",
            "args": ["acp"],
            "sha256": "27c459b7507a9d1c9177130113ddfc030dd2002a6377492a619eb0d8719bed02"
          }
        }
      }
    }
  ],
  "extensions": []
}"#;

    fn recorded() -> Registry {
        parse(RECORDED.as_bytes()).expect("the recorded registry reads")
    }

    #[test]
    fn every_agent_of_the_chat_is_in_the_registry() {
        let registry = recorded();
        for kind in AgentKind::ALL {
            assert!(registry.entry(registry_id(kind)).is_some(), "{kind:?}");
        }
    }

    #[test]
    fn a_program_built_for_the_computer_is_taken_over_the_package() {
        let claude = recorded()
            .distribution(AgentKind::ClaudeCode, "darwin-aarch64")
            .expect("the recorded registry has it");
        assert_eq!(
            claude,
            Distribution::Binary {
                version: "0.118.1".into(),
                archive_url: "https://github.com/agentclientprotocol/claude-agent-acp/releases/download/v0.118.1/claude-agent-acp-darwin-arm64.zip".into(),
                cmd: vec!["claude-agent-acp".into()],
                args: Vec::new(),
                env: BTreeMap::new(),
                sha256: Some(
                    "70b58429c886114e06c808ae7f3fa5367999920d2859eceaff6321aa431cabf0".into()
                ),
            }
        );
    }

    #[test]
    fn without_a_program_for_the_computer_the_package_is_taken() {
        // Claude's adapter has no program built for Windows.
        let claude = recorded()
            .distribution(AgentKind::ClaudeCode, "windows-x86_64")
            .expect("the recorded registry has it");
        assert_eq!(
            claude,
            Distribution::Npm {
                version: "0.118.1".into(),
                package: "@agentclientprotocol/claude-agent-acp@0.118.1".into(),
                args: Vec::new(),
                env: BTreeMap::new(),
            }
        );
        let gemini = recorded()
            .distribution(AgentKind::Gemini, "darwin-aarch64")
            .expect("the recorded registry has it");
        assert_eq!(
            gemini,
            Distribution::Npm {
                version: "0.74.1".into(),
                package: "@google/gemini-cli@0.74.1".into(),
                args: vec!["--acp".into()],
                env: BTreeMap::new(),
            }
        );
        assert!(matches!(
            recorded().distribution(AgentKind::Codex, "linux-x86_64"),
            Ok(Distribution::Npm { .. })
        ));
    }

    #[test]
    fn a_program_without_a_package_is_not_had_elsewhere() {
        assert_eq!(
            recorded().distribution(AgentKind::OpenCode, "linux-aarch64"),
            Err("opencode can't be installed on this computer from the list of agents.".into())
        );
    }

    #[test]
    fn a_program_may_have_no_checksum_and_a_path_written_for_windows() {
        let registry = recorded();
        let Ok(Distribution::Binary {
            cmd, args, sha256, ..
        }) = registry.distribution_of("cursor", "Cursor", "darwin-aarch64")
        else {
            panic!("Cursor is a program");
        };
        assert_eq!(cmd, ["dist-package", "cursor-agent"]);
        assert_eq!(args, ["acp"]);
        assert_eq!(sha256, None);
        let Ok(Distribution::Binary { cmd, .. }) =
            registry.distribution_of("cursor", "Cursor", "windows-x86_64")
        else {
            panic!("Cursor is a program");
        };
        assert_eq!(cmd, ["dist-package", "cursor-agent.cmd"]);
    }

    #[test]
    fn a_checksum_is_read_in_lower_case() {
        let Ok(Distribution::Binary { sha256, args, .. }) =
            recorded().distribution(AgentKind::OpenCode, "darwin-aarch64")
        else {
            panic!("opencode is a program");
        };
        assert_eq!(
            sha256.as_deref(),
            Some("bb743972e90a818371c432e7076646b7fb2872b94c8b3ebd31717de4c636253d")
        );
        assert_eq!(args, ["acp"]);
    }

    #[test]
    fn what_the_registry_asks_for_the_environment_is_read() {
        let auggie = recorded()
            .entry("auggie")
            .cloned()
            .expect("the recorded registry has it");
        let package = auggie
            .distribution
            .npx
            .expect("the recorded registry has it");
        assert_eq!(package.env["AUGMENT_DISABLE_AUTO_UPDATE"], "1");
    }

    #[test]
    fn what_cant_be_trusted_is_refused() {
        let with = |change: &dyn Fn(&mut Entry)| {
            let mut registry = recorded();
            let opencode = registry
                .agents
                .iter_mut()
                .find(|entry| entry.id == "opencode")
                .expect("the recorded registry has it");
            change(opencode);
            registry.distribution(AgentKind::OpenCode, "darwin-aarch64")
        };
        fn target(entry: &mut Entry) -> &mut Target {
            entry
                .distribution
                .binary
                .get_mut("darwin-aarch64")
                .expect("the recorded registry has it")
        }
        let refused = Err("opencode can't be installed from the list of agents.".to_string());
        assert_eq!(with(&|entry| entry.version = "../../x".into()), refused);
        assert_eq!(with(&|entry| entry.version = String::new()), refused);
        assert_eq!(
            with(&|entry| target(entry).cmd = "../opencode".into()),
            refused
        );
        assert_eq!(with(&|entry| target(entry).cmd = "/bin/sh".into()), refused);
        assert_eq!(
            with(&|entry| target(entry).cmd = "C:\\x.exe".into()),
            refused
        );
        assert_eq!(with(&|entry| target(entry).cmd = "./".into()), refused);
        assert_eq!(
            with(&|entry| target(entry).sha256 = Some("abc".into())),
            refused
        );
        assert_eq!(
            with(&|entry| target(entry).archive = "http://example.com/a.zip".into()),
            refused
        );
        let mut registry = recorded();
        let gemini = registry
            .agents
            .iter_mut()
            .find(|entry| entry.id == "gemini")
            .expect("the recorded registry has it");
        gemini
            .distribution
            .npx
            .as_mut()
            .expect("the recorded registry has it")
            .package = "--global".into();
        assert!(
            registry
                .distribution(AgentKind::Gemini, "darwin-aarch64")
                .is_err()
        );
    }

    #[test]
    fn an_agent_missing_from_the_registry_is_said_so() {
        let mut registry = recorded();
        registry.agents.retain(|entry| entry.id != "gemini");
        assert_eq!(
            registry.distribution(AgentKind::Gemini, "darwin-aarch64"),
            Err("Gemini CLI isn't in the list of agents.".into())
        );
    }

    #[test]
    fn a_registry_that_isnt_one_is_said_so() {
        assert_eq!(
            parse(b"<html>"),
            Err("The list of agents couldn't be read.".into())
        );
    }

    #[test]
    fn platforms_are_named_as_the_registry_names_them() {
        assert_eq!(
            platform_of("macos", "aarch64", false),
            Some("darwin-aarch64")
        );
        assert_eq!(platform_of("macos", "x86_64", false), Some("darwin-x86_64"));
        assert_eq!(platform_of("linux", "x86_64", false), Some("linux-x86_64"));
        assert_eq!(
            platform_of("linux", "aarch64", true),
            Some("linux-aarch64-musl")
        );
        assert_eq!(
            platform_of("windows", "x86_64", false),
            Some("windows-x86_64")
        );
        assert_eq!(
            platform_of("windows", "aarch64", false),
            Some("windows-aarch64")
        );
        assert_eq!(platform_of("freebsd", "x86_64", false), None);
        assert_eq!(platform_of("linux", "riscv64", false), None);
        // The computer the tests run on is one of them.
        assert!(platform().is_some());
    }
}
