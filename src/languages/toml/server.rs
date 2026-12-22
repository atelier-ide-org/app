//! Finding, installing and starting taplo, the language server of TOML (`taplo lsp stdio`): a
//! `taplo` on the PATH, else the release the IDE downloads in its own folder
//! (`~/.atelier/lsp/taplo`), checked against its SHA-256. The server is told the JSON schemas of
//! the files the IDE knows (`Cargo.toml`, `pyproject.toml`…), from SchemaStore: it checks their
//! values and completes their keys.

use crate::languages::{
    downloads,
    javascript::server::managed_dir,
    lsp::{
        Client, Launch,
        provider::{Control, with_control},
    },
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

pub static CONTROL: Mutex<Control> = Mutex::new(Control::new());

const VERSION: &str = "0.10.0";
/// The release of each system: its file and the SHA-256 of that file.
const ASSETS: [(&str, &str, &str, &str); 6] = [
    (
        "windows",
        "x86_64",
        "taplo-windows-x86_64.zip",
        "1615eed140039bd58e7089109883b1c434de5d6de8f64a993e6e8c80ca57bdf9",
    ),
    (
        "windows",
        "aarch64",
        "taplo-windows-aarch64.zip",
        "65a50c5d3b78f6014e6bc6d64eb6dc1d4992bc236589c9bb29e5609fc3454674",
    ),
    (
        "linux",
        "x86_64",
        "taplo-linux-x86_64.gz",
        "8fe196b894ccf9072f98d4e1013a180306e17d244830b03986ee5e8eabeb6156",
    ),
    (
        "linux",
        "aarch64",
        "taplo-linux-aarch64.gz",
        "033681d01eec8376c3fd38fa3703c79316f5e14bb013d859943b60a07bccdcc3",
    ),
    (
        "macos",
        "x86_64",
        "taplo-darwin-x86_64.gz",
        "898122cde3a0b1cd1cbc2d52d3624f23338218c91b5ddb71518236a4c2c10ef2",
    ),
    (
        "macos",
        "aarch64",
        "taplo-darwin-aarch64.gz",
        "713734314c3e71894b9e77513c5349835eefbd52908445a0d73b0c7dc469347d",
    ),
];

/// The schemas of the files the IDE knows: a pattern of their address, and the schema.
pub const SCHEMAS: [(&str, &str); 4] = [
    (r".*/Cargo\.toml$", "https://www.schemastore.org/cargo.json"),
    (
        r".*/pyproject\.toml$",
        "https://raw.githubusercontent.com/SchemaStore/schemastore/master/src/schemas/json/pyproject.json",
    ),
    (
        r".*/rust-toolchain\.toml$",
        "https://www.schemastore.org/rust-toolchain.json",
    ),
    (
        r".*/\.cargo/config(\.toml)?$",
        "https://www.schemastore.org/cargo-config.json",
    ),
];

/// The catalog of SchemaStore, for the other files it knows.
const CATALOG: &str = "https://www.schemastore.org/api/json/catalog.json";

fn control<R>(f: impl FnOnce(&mut Control) -> R) -> R {
    with_control(&CONTROL, f)
}

/// The release for a system (`std::env::consts::OS` and `ARCH`): its file and its SHA-256.
pub fn asset(os: &str, arch: &str) -> Option<(&'static str, &'static str)> {
    ASSETS
        .iter()
        .find(|(o, a, _, _)| *o == os && *a == arch)
        .map(|(_, _, file, sha)| (*file, *sha))
}

fn executable() -> &'static str {
    if cfg!(windows) { "taplo.exe" } else { "taplo" }
}

/// The taplo the IDE downloaded, when it is there.
fn installed() -> Option<PathBuf> {
    let home = managed_dir().join("taplo").join(VERSION);
    Some(home.join(executable())).filter(|p| p.is_file())
}

/// What taplo is told when it asks for its settings, under the section it is given.
pub fn settings() -> Value {
    let associations: serde_json::Map<String, Value> = SCHEMAS
        .iter()
        .map(|(pattern, url)| (pattern.to_string(), json!(url)))
        .collect();
    json!({
        "evenBetterToml": {
            "schema": {
                "enabled": true,
                "catalogs": [CATALOG],
                "associations": associations,
                "links": false,
            },
            "completion": {"maxKeys": 5},
        }
    })
}

pub fn launch() -> Option<Launch> {
    let program = downloads::on_path(&["taplo", "taplo-full"]).or_else(installed)?;
    Some(Launch {
        program,
        args: vec!["lsp".into(), "stdio".into()],
        options: json!({
            "configurationSection": "evenBetterToml",
            "cachePath": managed_dir().join("taplo-cache").to_string_lossy(),
        }),
        settings: settings(),
    })
}

/// The notifications that give taplo the schemas of the files the IDE knows, as the extension
/// of VS Code does.
pub fn associations() -> Vec<Value> {
    SCHEMAS
        .iter()
        .map(|(pattern, url)| {
            json!({
                "documentUri": null,
                "schemaUri": url,
                "rule": {"regex": pattern},
                "priority": 75,
                "meta": {"source": "Atelier"},
            })
        })
        .collect()
}

/// Starts taplo for a project and tells it the schemas.
pub fn start(
    root: &Path,
    repaint: Arc<dyn Fn() + Send + Sync>,
) -> Option<Result<Arc<Client>, String>> {
    let launch = launch()?;
    let started = Client::start(&launch, root, repaint).map_err(|e| format!("{e:#}"));
    if let Ok(client) = &started {
        // Sent once the server is initialized.
        for params in associations() {
            client.notify("taplo/associateSchema", params);
        }
    }
    Some(started)
}

/// Downloads taplo in the IDE's folder, in the background.
pub fn install() {
    let started = control(|c| !std::mem::replace(&mut c.installing, true));
    if !started {
        return;
    }
    thread::spawn(|| {
        let result = match asset(std::env::consts::OS, std::env::consts::ARCH) {
            None => Err(trf!(
                "debugging.adapters.unsupported_system",
                name = "taplo"
            )),
            Some((file, sha256)) => {
                let url =
                    format!("https://github.com/tamasfe/taplo/releases/download/{VERSION}/{file}");
                if file.ends_with(".zip") {
                    let archive = downloads::archive("taplo", VERSION, url, sha256);
                    downloads::ensure(&archive, Path::new(executable())).map(|_| ())
                } else {
                    downloads::ensure_gz("taplo", VERSION, &url, sha256).map(|_| ())
                }
            }
        };
        control(|c| {
            c.installing = false;
            match result {
                Ok(()) => {
                    c.restart_requested = true;
                    c.messages
                        .push((tr!("toml.server_installed").into(), false));
                }
                Err(e) => c
                    .messages
                    .push((trf!("toml.cannot_install_server", e = e), true)),
            }
        });
    });
}
