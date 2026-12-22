//! java-debug (`com.microsoft.java.debug.plugin`), the bundle jdtls loads when it starts to
//! debug the programs of a project. The IDE downloads the jar from Maven Central into its data
//! folder, one version it knows the checksum of.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// The last version that gives the port of its adapter without a token: the debug session
/// connects to a plain socket.
const VERSION: &str = "0.53.1";
const SHA256: &str = "4f4778d452a6a0665536f43ce4e32403a24be6593336b80dc85a322912859e24";
const REPOSITORY: &str =
    "https://repo1.maven.org/maven2/com/microsoft/java/com.microsoft.java.debug.plugin";

fn name() -> String {
    format!("com.microsoft.java.debug.plugin-{VERSION}.jar")
}

/// The folder the IDE keeps the jar in (under `ATELIER_LSP_DIR` when it is set, for tests).
pub fn dir() -> PathBuf {
    match std::env::var_os("ATELIER_LSP_DIR") {
        Some(dir) => PathBuf::from(dir).join("java-debug"),
        None => crate::cli::data_dir().join("debug").join("java"),
    }
}

/// The jar in `dir`, when it is there.
pub fn installed(dir: &Path) -> Option<PathBuf> {
    Some(dir.join(name())).filter(|jar| jar.is_file())
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Keeps `bytes` as the jar of `dir`, when they are the jar the IDE knows.
pub(super) fn store(dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    if sha256(bytes) != SHA256 {
        return Err(trf!("java.debugger_checksum", file = name()));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let jar = dir.join(name());
    // Written beside, then renamed: jdtls never reads half a jar.
    let staging = jar.with_extension(format!("download-{}", std::process::id()));
    std::fs::write(&staging, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&staging, &jar).map_err(|e| {
        let _ = std::fs::remove_file(&staging);
        e.to_string()
    })?;
    Ok(jar)
}

/// The jar in `dir`, downloaded and verified when it is not there yet.
pub fn install(dir: &Path) -> Result<PathBuf, String> {
    if let Some(jar) = installed(dir) {
        return Ok(jar);
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let mut response = agent
        .get(format!("{REPOSITORY}/{VERSION}/{}", name()))
        .header("User-Agent", "atelier-ide")
        .call()
        .map_err(|e| e.to_string())?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    store(dir, &bytes)
}

/// The `initializationOptions` of jdtls: the bundles it loads, and what the IDE can do besides
/// the protocol: the Move dialog, without which jdtls offers no move among its refactorings.
pub fn options(bundle: Option<&Path>) -> Value {
    let mut options = json!({"extendedClientCapabilities": {"moveRefactoringSupport": true}});
    if let Some(jar) = bundle {
        options["bundles"] = json!([jar.to_string_lossy()]);
    }
    options
}

#[cfg(test)]
#[path = "../../../test/languages/java/bundle/tests.rs"]
mod tests;
