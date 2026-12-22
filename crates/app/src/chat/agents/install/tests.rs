//! Installs tried with a fake network and a fake npm, in folders of their
//! own: nothing is downloaded and nothing run.

use super::*;
use std::cell::RefCell;

/// A network that has the files it is given, by their address.
#[derive(Default)]
struct FakeFetch {
    files: HashMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl FakeFetch {
    fn with(mut self, url: &str, bytes: Vec<u8>) -> Self {
        self.files.insert(url.to_string(), bytes);
        self
    }
}

impl Fetch for FakeFetch {
    fn fetch_into(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), String> {
        self.asked.borrow_mut().push(url.to_string());
        let bytes = self
            .files
            .get(url)
            .ok_or_else(|| "The download didn't finish. Check your connection.".to_string())?;
        assert!(bytes.len() as u64 <= limit);
        let total = bytes.len() as u64;
        progress(total / 2, Some(total));
        fs::write(file, bytes).expect("the test's files are written");
        progress(total, Some(total));
        Ok(())
    }
}

/// An npm that installs a package with the `bin` given, or fails.
struct FakeNpm {
    bin: serde_json::Value,
    fails: Option<String>,
    launches: RefCell<Vec<Launch>>,
}

impl FakeNpm {
    fn installing(bin: serde_json::Value) -> Self {
        Self {
            bin,
            fails: None,
            launches: RefCell::default(),
        }
    }
}

impl Run for FakeNpm {
    fn run_to_end(&self, launch: &Launch, time: Duration) -> Result<(), String> {
        assert_eq!(time, NPM_TIME);
        self.launches.borrow_mut().push(launch.clone());
        if let Some(error) = &self.fails {
            return Err(error.clone());
        }
        let arguments: Vec<String> = launch
            .arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        let prefix = PathBuf::from(&arguments[2]);
        let name = package_name(arguments.last().expect("a package"));
        let package = prefix.join("node_modules").join(name);
        fs::create_dir_all(&package).expect("the test's files are written");
        fs::write(
            package.join("package.json"),
            serde_json::to_vec(&serde_json::json!({ "name": name, "bin": self.bin }))
                .expect("JSON"),
        )
        .expect("the test's files are written");
        let bins = prefix.join("node_modules").join(".bin");
        fs::create_dir_all(&bins).expect("the test's files are written");
        let names: Vec<String> = match &self.bin {
            serde_json::Value::String(_) => {
                vec![name.rsplit('/').next().expect("a name").to_string()]
            }
            serde_json::Value::Object(bins) => bins.keys().cloned().collect(),
            _ => Vec::new(),
        };
        for bin in names {
            let file = if cfg!(windows) {
                format!("{bin}.cmd")
            } else {
                bin
            };
            fs::write(bins.join(file), "#!/usr/bin/env node\n")
                .expect("the test's files are written");
        }
        Ok(())
    }
}

/// No npm on this computer.
fn no_npm() -> Option<PathBuf> {
    None
}

fn npm_at() -> Option<PathBuf> {
    Some(PathBuf::from("/usr/local/bin/npm"))
}

/// What an install tells of how far it is, kept.
type Steps = RefCell<Vec<Progress>>;

/// Keeps `progress` in `told`.
fn tell(told: &Steps, progress: Progress) {
    told.borrow_mut().push(progress);
}

/// A .zip of `files`, each with its unix mode.
fn zip_of(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for (name, bytes, mode) in files {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(*mode);
        zip.start_file(*name, options)
            .expect("the archive is written");
        zip.write_all(bytes).expect("the archive is written");
    }
    zip.finish().expect("the archive is written").into_inner()
}

/// A .tar.gz of `files`, each with its mode, written as they are named,
/// whatever the name: the archive's own writer refuses one that goes up.
fn tar_gz_of(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, bytes, mode) in files {
        let mut header = tar::Header::new_old();
        let field = &mut header.as_old_mut().name;
        field[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(bytes.len() as u64);
        header.set_mode(*mode);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        tar.append(&header, *bytes).expect("the archive is written");
    }
    let tar = tar.into_inner().expect("the archive is written");
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).expect("the archive is written");
    gz.finish().expect("the archive is written")
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

const OPENCODE_URL: &str = "https://example.com/opencode.zip";

fn opencode(version: &str, archive: &[u8]) -> Distribution {
    Distribution::Binary {
        version: version.into(),
        archive_url: OPENCODE_URL.into(),
        cmd: vec!["opencode".into()],
        args: vec!["acp".into()],
        env: BTreeMap::new(),
        sha256: Some(sha256(archive)),
    }
}

/// What is left in `folder`, by name.
fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("the folder is read")
        .map(|entry| {
            entry
                .expect("the folder is read")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn a_program_is_downloaded_checked_unpacked_and_noted() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let archive = zip_of(&[
        ("opencode", b"#!/bin/sh\n", 0o755),
        ("LICENSE", b"MIT", 0o644),
    ]);
    let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    let progress = Steps::default();
    let done = install_from(
        AgentKind::OpenCode,
        &opencode("2.6.6", &archive),
        root.path(),
        &tools,
        &mut |step| tell(&progress, step),
    )
    .expect("it installs");
    let folder = root.path().join("opencode");
    assert_eq!(
        done,
        Installed {
            version: "2.6.6".into(),
            program: folder.join("2.6.6").join("opencode"),
            arguments: vec!["acp".into()],
            environment: BTreeMap::new(),
        }
    );
    let total = archive.len() as u64;
    assert_eq!(
        progress.into_inner(),
        [
            Progress::Downloading {
                done: total / 2,
                total: Some(total)
            },
            Progress::Downloading {
                done: total,
                total: Some(total)
            },
            Progress::Unpacking,
            Progress::Installing,
        ]
    );
    // Read back, as the chat finds it.
    assert_eq!(installed(AgentKind::OpenCode, root.path()), Some(done));
    // Nothing is left of the download.
    assert_eq!(names_in(root.path()), ["opencode"]);
    assert_eq!(names_in(&folder), ["2.6.6", "installed.json"]);
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(folder.join("installed.json")).expect("the test's files are written"),
    )
    .expect("the test's files are written");
    assert_eq!(
        manifest["program"],
        serde_json::json!(["2.6.6", "opencode"])
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |name: &str| {
            fs::metadata(folder.join("2.6.6").join(name))
                .expect("the test's files are written")
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode("opencode"), 0o755);
        assert_eq!(mode("LICENSE"), 0o644);
    }
}

#[test]
fn a_program_in_a_tar_gz_without_a_checksum_is_installed() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let url = "https://example.com/agent-cli-package.tar.gz";
    // The mode its archive gives it is 0o644: it is made runnable anyway.
    let archive = tar_gz_of(&[
        ("dist-package/cursor-agent", b"#!/bin/sh\n", 0o644),
        ("dist-package/index.js", b"", 0o644),
    ]);
    let fetch = FakeFetch::default().with(url, archive);
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    let cursor = Distribution::Binary {
        version: "2026.12.15".into(),
        archive_url: url.into(),
        cmd: vec!["dist-package".into(), "cursor-agent".into()],
        args: vec!["acp".into()],
        env: BTreeMap::new(),
        sha256: None,
    };
    let installed = install_from(
        AgentKind::OpenCode,
        &cursor,
        root.path(),
        &tools,
        &mut |_| {},
    )
    .expect("it installs");
    assert_eq!(
        installed.program,
        root.path()
            .join("opencode")
            .join("2026.12.15")
            .join("dist-package")
            .join("cursor-agent")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&installed.program)
            .expect("the test's files are written")
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111);
    }
}

#[test]
fn an_archive_that_isnt_the_one_named_is_refused() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let archive = zip_of(&[("opencode", b"#!/bin/sh\n", 0o755)]);
    let fetch = FakeFetch::default().with(OPENCODE_URL, archive);
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    let other = zip_of(&[("opencode", b"#!/bin/sh\necho other\n", 0o755)]);
    let refused = install_from(
        AgentKind::OpenCode,
        &opencode("2.6.6", &other),
        root.path(),
        &tools,
        &mut |_| {},
    );
    assert_eq!(
        refused,
        Err(
            "The download of opencode isn't the one the list of agents names, so it wasn't installed."
                .into()
        )
    );
    assert_eq!(installed(AgentKind::OpenCode, root.path()), None);
    // Neither the download nor anything of it is left.
    assert_eq!(names_in(root.path()), ["opencode"]);
    assert!(names_in(&root.path().join("opencode")).is_empty());
}

#[test]
fn an_archive_with_a_name_that_leads_out_is_refused_whole() {
    for archive in [
        zip_of(&[
            ("opencode", b"#!/bin/sh\n", 0o755),
            ("../../escaped", b"", 0o644),
        ]),
        tar_gz_of(&[
            ("opencode", b"#!/bin/sh\n", 0o755),
            ("../../escaped", b"", 0o644),
        ]),
        zip_of(&[("/tmp/escaped", b"", 0o644)]),
        tar_gz_of(&[("/tmp/escaped", b"", 0o644)]),
    ] {
        let outside = tempfile::tempdir().expect("a folder for the test");
        let root = outside.path().join("data").join("agents");
        let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
        let npm = FakeNpm::installing(serde_json::Value::Null);
        let tools = Tools {
            fetch: &fetch,
            run: &npm,
            npm: &no_npm,
        };
        let refused = install_from(
            AgentKind::OpenCode,
            &opencode("2.6.6", &archive),
            &root,
            &tools,
            &mut |_| {},
        );
        assert_eq!(
            refused,
            Err("The download holds a file that would be put outside its folder, so it wasn't installed.".into())
        );
        assert_eq!(installed(AgentKind::OpenCode, &root), None);
        assert!(!outside.path().join("escaped").exists());
        assert!(!outside.path().join("data").join("escaped").exists());
        assert!(names_in(&root.join("opencode")).is_empty());
    }
}

#[cfg(unix)]
#[test]
fn a_link_that_leads_out_is_refused() {
    let link = |target: &str| {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.add_symlink("lib/escape", target, options)
            .expect("the archive is written");
        zip.start_file("opencode", options.unix_permissions(0o755))
            .expect("the archive is written");
        zip.finish().expect("the archive is written").into_inner()
    };
    for target in ["../../outside", "/etc", "a/../../.."] {
        let root = tempfile::tempdir().expect("a folder for the test");
        let archive = link(target);
        let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
        let npm = FakeNpm::installing(serde_json::Value::Null);
        let tools = Tools {
            fetch: &fetch,
            run: &npm,
            npm: &no_npm,
        };
        let refused = install_from(
            AgentKind::OpenCode,
            &opencode("2.6.6", &archive),
            root.path(),
            &tools,
            &mut |_| {},
        );
        assert!(refused.is_err(), "{target}");
    }
    // One that stays in is made.
    let root = tempfile::tempdir().expect("a folder for the test");
    let archive = link("../opencode");
    let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    let installed = install_from(
        AgentKind::OpenCode,
        &opencode("2.6.6", &archive),
        root.path(),
        &tools,
        &mut |_| {},
    )
    .expect("it installs");
    let made = installed.program.with_file_name("lib").join("escape");
    assert_eq!(
        fs::read_link(made).expect("the test's files are written"),
        PathBuf::from("../opencode")
    );
}

#[test]
fn links_are_read_from_their_folder() {
    let parts = |path: &str| -> Vec<String> { path.split('/').map(str::to_string).collect() };
    assert_eq!(link_target(&parts("a/b/l"), "../c"), Some(parts("a/c")));
    assert_eq!(link_target(&parts("a/l"), "../c/d"), Some(parts("c/d")));
    assert_eq!(link_target(&parts("l"), "c"), Some(parts("c")));
    assert_eq!(link_target(&parts("a/l"), "../.."), None);
    assert_eq!(link_target(&parts("a/b/l"), "c/../.."), None);
    assert_eq!(link_target(&parts("l"), "/etc"), None);
    assert_eq!(link_target(&parts("l"), "C:\\x"), None);
}

#[test]
fn a_download_that_isnt_an_archive_is_said_so() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let page = b"<html>Not found</html>".to_vec();
    let fetch = FakeFetch::default().with(OPENCODE_URL, page.clone());
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    assert_eq!(
        install_from(
            AgentKind::OpenCode,
            &opencode("2.6.6", &page),
            root.path(),
            &tools,
            &mut |_| {},
        ),
        Err("The download isn't an archive that can be unpacked.".into())
    );
}

#[test]
fn an_archive_without_the_program_is_said_so() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let archive = zip_of(&[("README", b"", 0o644)]);
    let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    assert_eq!(
        install_from(
            AgentKind::OpenCode,
            &opencode("2.6.6", &archive),
            root.path(),
            &tools,
            &mut |_| {},
        ),
        Err("The download of opencode doesn't hold its program.".into())
    );
    assert_eq!(installed(AgentKind::OpenCode, root.path()), None);
}

#[test]
fn a_new_version_takes_the_place_of_the_one_before() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let npm = FakeNpm::installing(serde_json::Value::Null);
    for version in ["2.6.5", "2.6.6"] {
        let archive = zip_of(&[("opencode", version.as_bytes(), 0o755)]);
        let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
        let tools = Tools {
            fetch: &fetch,
            run: &npm,
            npm: &no_npm,
        };
        install_from(
            AgentKind::OpenCode,
            &opencode(version, &archive),
            root.path(),
            &tools,
            &mut |_| {},
        )
        .expect("it installs");
    }
    let folder = root.path().join("opencode");
    assert_eq!(names_in(&folder), ["2.6.6", "installed.json"]);
    let now = installed(AgentKind::OpenCode, root.path()).expect("it is installed");
    assert_eq!(now.version, "2.6.6");
    assert_eq!(
        fs::read(now.program).expect("the test's files are written"),
        b"2.6.6"
    );
}

#[test]
fn a_failed_update_keeps_the_version_installed() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let archive = zip_of(&[("opencode", b"2.6.5", 0o755)]);
    let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    install_from(
        AgentKind::OpenCode,
        &opencode("2.6.5", &archive),
        root.path(),
        &tools,
        &mut |_| {},
    )
    .expect("it installs");
    let wrong = zip_of(&[("opencode", b"2.6.6", 0o755)]);
    let fetch = FakeFetch::default().with(OPENCODE_URL, wrong);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    assert!(
        install_from(
            AgentKind::OpenCode,
            &opencode("2.6.6", &archive),
            root.path(),
            &tools,
            &mut |_| {},
        )
        .is_err()
    );
    let kept = installed(AgentKind::OpenCode, root.path()).expect("it is installed");
    assert_eq!(kept.version, "2.6.5");
    assert_eq!(
        fs::read(kept.program).expect("the test's files are written"),
        b"2.6.5"
    );
}

#[test]
fn a_package_needs_node() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let fetch = FakeFetch::default();
    let npm = FakeNpm::installing(serde_json::json!("dist/index.js"));
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    let gemini = Distribution::Npm {
        version: "0.74.1".into(),
        package: "@google/gemini-cli@0.74.1".into(),
        args: vec!["--acp".into()],
        env: BTreeMap::new(),
    };
    assert_eq!(
        install_from(AgentKind::Gemini, &gemini, root.path(), &tools, &mut |_| {}),
        Err(NEEDS_NODE.into())
    );
    assert!(npm.launches.borrow().is_empty());
}

#[test]
fn a_package_is_installed_by_npm_in_a_folder_of_its_own() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let fetch = FakeFetch::default();
    // As Gemini CLI's package.json names its program.
    let npm = FakeNpm::installing(serde_json::json!({ "gemini": "bundle/gemini.js" }));
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &npm_at,
    };
    let gemini = Distribution::Npm {
        version: "0.74.1".into(),
        package: "@google/gemini-cli@0.74.1".into(),
        args: vec!["--acp".into()],
        env: BTreeMap::from([("NO_UPDATE".into(), "1".into())]),
    };
    let progress = Steps::default();
    let installed = install_from(
        AgentKind::Gemini,
        &gemini,
        root.path(),
        &tools,
        &mut |step| tell(&progress, step),
    )
    .expect("it installs");
    assert_eq!(progress.into_inner(), [Progress::Installing]);
    let bin = if cfg!(windows) {
        "gemini.cmd"
    } else {
        "gemini"
    };
    let folder = root.path().join("gemini");
    assert_eq!(
        installed,
        Installed {
            version: "0.74.1".into(),
            program: folder
                .join("0.74.1")
                .join("node_modules")
                .join(".bin")
                .join(bin),
            arguments: vec!["--acp".into()],
            environment: BTreeMap::from([("NO_UPDATE".into(), "1".into())]),
        }
    );
    let launches = npm.launches.borrow();
    let [launch] = launches.as_slice() else {
        panic!("npm runs once");
    };
    let staging = folder.join(".0.74.1.partial");
    assert_eq!(launch.program, PathBuf::from("/usr/local/bin/npm"));
    assert_eq!(launch.folder, staging);
    assert_eq!(
        launch.arguments,
        [
            OsString::from("install"),
            "--prefix".into(),
            staging.into(),
            "--no-global".into(),
            "--no-audit".into(),
            "--no-fund".into(),
            "--loglevel=error".into(),
            "@google/gemini-cli@0.74.1".into(),
        ]
    );
    assert_eq!(names_in(&folder), ["0.74.1", "installed.json"]);
}

#[test]
fn a_package_with_several_programs_runs_the_one_of_its_name() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let fetch = FakeFetch::default();
    let npm = FakeNpm::installing(serde_json::json!({
        "codex-acp": "bin/codex-acp.js",
        "codex-acp-debug": "bin/debug.js",
    }));
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &npm_at,
    };
    let codex = Distribution::Npm {
        version: "2.16.1".into(),
        package: "@agentclientprotocol/codex-acp@2.16.1".into(),
        args: Vec::new(),
        env: BTreeMap::new(),
    };
    let installed = install_from(AgentKind::Codex, &codex, root.path(), &tools, &mut |_| {})
        .expect("it installs");
    let bin = if cfg!(windows) {
        "codex-acp.cmd"
    } else {
        "codex-acp"
    };
    assert_eq!(installed.program.file_name().expect("a program"), bin);
}

#[test]
fn what_npm_says_when_it_fails_is_told() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let fetch = FakeFetch::default();
    let mut npm = FakeNpm::installing(serde_json::json!("index.js"));
    npm.fails = Some("npm error code E404\nnpm error 404 Not Found\n\n".into());
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &npm_at,
    };
    let codex = Distribution::Npm {
        version: "2.16.1".into(),
        package: "@agentclientprotocol/codex-acp@2.16.1".into(),
        args: Vec::new(),
        env: BTreeMap::new(),
    };
    assert_eq!(
        install_from(AgentKind::Codex, &codex, root.path(), &tools, &mut |_| {}),
        Err("npm couldn't install Codex: npm error 404 Not Found".into())
    );
    assert_eq!(installed(AgentKind::Codex, root.path()), None);
    assert!(names_in(&root.path().join("codex-acp")).is_empty());
}

#[test]
fn packages_are_named_without_their_version() {
    assert_eq!(
        package_name("@google/gemini-cli@0.74.1"),
        "@google/gemini-cli"
    );
    assert_eq!(package_name("droid@1.38.0"), "droid");
    assert_eq!(package_name("@scope/name"), "@scope/name");
    assert_eq!(package_name("plain"), "plain");
}

/// A registry with opencode built for this computer, in `archive`.
fn registry_with(version: &str, archive: &[u8]) -> Vec<u8> {
    let platform = registry::platform().expect("a platform the registry names");
    serde_json::to_vec(&serde_json::json!({
        "version": "1.0.0",
        "agents": [{
            "id": "opencode",
            "name": "OpenCode",
            "version": version,
            "distribution": { "binary": { platform: {
                "archive": OPENCODE_URL,
                "cmd": "./opencode",
                "args": ["acp"],
                "sha256": sha256(archive),
            } } },
        }],
    }))
    .expect("JSON")
}

#[test]
fn the_newest_version_is_installed_from_the_registry_and_kept() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let archive = zip_of(&[("opencode", b"#!/bin/sh\n", 0o755)]);
    let fetch = FakeFetch::default()
        .with(registry::URL, registry_with("2.6.6", &archive))
        .with(OPENCODE_URL, archive);
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    let first =
        install_with(AgentKind::OpenCode, root.path(), &tools, &mut |_| {}).expect("it installs");
    assert_eq!(first.version, "2.6.6");
    assert_eq!(*fetch.asked.borrow(), [registry::URL, OPENCODE_URL]);
    // Installed already: only the registry is asked.
    let again =
        install_with(AgentKind::OpenCode, root.path(), &tools, &mut |_| {}).expect("it installs");
    assert_eq!(again, first);
    assert_eq!(
        *fetch.asked.borrow(),
        [registry::URL, OPENCODE_URL, registry::URL]
    );
    assert_eq!(names_in(root.path()), ["opencode"]);
}

#[test]
fn an_unreachable_registry_is_said_so() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let fetch = FakeFetch::default();
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    assert_eq!(
        install_with(AgentKind::OpenCode, root.path(), &tools, &mut |_| {}),
        Err("The download didn't finish. Check your connection.".into())
    );
}

#[test]
fn an_agent_whose_program_went_is_not_installed() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let archive = zip_of(&[("opencode", b"#!/bin/sh\n", 0o755)]);
    let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    let installed_now = install_from(
        AgentKind::OpenCode,
        &opencode("2.6.6", &archive),
        root.path(),
        &tools,
        &mut |_| {},
    )
    .expect("it installs");
    fs::remove_file(installed_now.program).expect("the test's files are written");
    assert_eq!(installed(AgentKind::OpenCode, root.path()), None);
    assert_eq!(installed(AgentKind::Gemini, root.path()), None);
}

#[test]
fn a_manifest_that_leads_out_is_not_followed() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let folder = root.path().join("opencode");
    fs::create_dir_all(&folder).expect("the test's files are written");
    fs::write(root.path().join("evil"), "").expect("the test's files are written");
    fs::write(
        folder.join(MANIFEST),
        r#"{"version":"1","program":["..","evil"],"arguments":[]}"#,
    )
    .expect("the test's files are written");
    assert_eq!(installed(AgentKind::OpenCode, root.path()), None);
}

#[test]
fn uninstalling_removes_every_version() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let archive = zip_of(&[("opencode", b"#!/bin/sh\n", 0o755)]);
    let fetch = FakeFetch::default().with(OPENCODE_URL, archive.clone());
    let npm = FakeNpm::installing(serde_json::Value::Null);
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &no_npm,
    };
    install_from(
        AgentKind::OpenCode,
        &opencode("2.6.6", &archive),
        root.path(),
        &tools,
        &mut |_| {},
    )
    .expect("it installs");
    uninstall(AgentKind::OpenCode, root.path()).expect("it is removed");
    assert_eq!(installed(AgentKind::OpenCode, root.path()), None);
    assert!(names_in(root.path()).is_empty());
    // Nothing there is nothing to remove.
    uninstall(AgentKind::OpenCode, root.path()).expect("it is removed");
}

#[test]
fn agents_go_beside_the_users_profile_and_in_a_profile_for_trying() {
    let data = Path::new("/data/Navi");
    assert_eq!(root_of(&data.join("profile"), false), data.join("agents"));
    let trying = Path::new("/tmp/try");
    assert_eq!(root_of(trying, true), trying.join("agents"));
}

#[test]
fn the_engines_fetches_are_apart_from_the_others() {
    assert!(!asked(FetchId(1 << 62)));
    assert!(!asked(FetchId(1 << 63)));
    assert!(!asked(FetchId((1 << 62) + (1 << 44))));
    assert!(asked(FetchId(FIRST_FETCH + 1)));
    // Told to no one, as no fetch was made here.
    assert!(saving(FetchId(FIRST_FETCH + 1), 10));
    assert!(saved(FetchId(FIRST_FETCH + 1), Ok(10)));
    assert!(!saved(FetchId(1), Ok(10)));
}

#[test]
fn a_package_with_one_program_unnamed_runs_it_by_the_packages_name() {
    let root = tempfile::tempdir().expect("a folder for the test");
    let fetch = FakeFetch::default();
    let npm = FakeNpm::installing(serde_json::json!("dist/index.js"));
    let tools = Tools {
        fetch: &fetch,
        run: &npm,
        npm: &npm_at,
    };
    let claude = Distribution::Npm {
        version: "0.118.1".into(),
        package: "@agentclientprotocol/claude-agent-acp@0.118.1".into(),
        args: Vec::new(),
        env: BTreeMap::new(),
    };
    let done = install_from(
        AgentKind::ClaudeCode,
        &claude,
        root.path(),
        &tools,
        &mut |_| {},
    )
    .expect("it installs");
    let bin = if cfg!(windows) {
        "claude-agent-acp.cmd"
    } else {
        "claude-agent-acp"
    };
    assert_eq!(done.program.file_name().expect("a program"), bin);
}

#[test]
fn an_agent_of_npms_does_not_run_without_node_and_another_does() {
    let of_npm = Path::new("agents/claude-acp/0.1.0/node_modules/.bin/claude-agent-acp.cmd");
    let own = Path::new("agents/opencode/2.6.6/opencode.exe");
    assert_eq!(lacks_node_among(of_npm, |_| false), Some(NEEDS_NODE));
    assert_eq!(lacks_node_among(of_npm, |_| true), None);
    assert_eq!(lacks_node_among(own, |_| false), None);
}
