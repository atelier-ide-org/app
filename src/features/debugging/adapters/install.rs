//! Getting the adapters the IDE downloads: codelldb, js-debug and netcoredbg from their releases
//! on GitHub, debugpy from PyPI. Each is unpacked once in the data folder of the IDE (`debug/<name>/
//! <version>`), never in the project, and its archive is checked against the SHA-256 written
//! here: a newer adapter comes with a newer IDE.

use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// An archive of an adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    /// Its folder in the data of the IDE, and its name in the messages.
    pub name: &'static str,
    pub version: &'static str,
    pub url: String,
    /// In lower-case hexadecimal.
    pub sha256: &'static str,
    /// A zip (`.vsix`, `.whl`), else a `.tar.gz`.
    pub zip: bool,
}

const CODELLDB_VERSION: &str = "1.12.3";
/// The `.vsix` of codelldb for each system, with its SHA-256.
const CODELLDB_ASSETS: [(&str, &str, &str, &str); 6] = [
    (
        "windows",
        "x86_64",
        "codelldb-win32-x64.vsix",
        "a916e509308dac817732f63ca604a8b93ed29cd16f38a2fa9f0b64ed58e8f51a",
    ),
    (
        "linux",
        "x86_64",
        "codelldb-linux-x64.vsix",
        "1cd7f386598022b51a5b93b9ffa23e812b23f519cfe1833384ec4bef4bfd1be1",
    ),
    (
        "linux",
        "aarch64",
        "codelldb-linux-arm64.vsix",
        "0887f67d440554617894266f80706b700907c36b95e6e49d23b95a0e05318101",
    ),
    (
        "linux",
        "arm",
        "codelldb-linux-armhf.vsix",
        "20294f0ea876a73c662bb09b1814551a859dc77156564b62c75acf1088ecaf30",
    ),
    (
        "macos",
        "x86_64",
        "codelldb-darwin-x64.vsix",
        "e25cc716b94c62c07fec268ff2785d2b797245b160502baef8b9c970a0c4d8e8",
    ),
    (
        "macos",
        "aarch64",
        "codelldb-darwin-arm64.vsix",
        "2f114a990e1b368dd1dbd33c80c0e719767af2d228391ec0df0571c957f9ac91",
    ),
];

const JS_DEBUG_VERSION: &str = "1.151.0";
const JS_DEBUG_SHA256: &str = "e106f4b93e28240a6d02587709c9b243b866f0fa4a2db3fc44d6e7f69bef27d4";

const DEBUGPY_VERSION: &str = "1.8.22";
/// The wheel of debugpy that every Python runs.
const DEBUGPY_URL: &str = "https://files.pythonhosted.org/packages/56/3d/c7dc9f35bc9e22cdb53679f844bee40fd5cff871862f60595869a433400d/debugpy-1.8.22-py2.py3-none-any.whl";
const DEBUGPY_SHA256: &str = "a9e9d3550e15ca479c59333e90845029190531f0cacfedab3b815a57bd913947";

const NETCOREDBG_VERSION: &str = "3.2.0-1092";
/// The archive of netcoredbg for each system, with its SHA-256; a zip or a `.tar.gz`.
const NETCOREDBG_ASSETS: [(&str, &str, &str, &str, bool); 4] = [
    (
        "windows",
        "x86_64",
        "netcoredbg-win64.zip",
        "3c410a45fa502415203a94fcb88654af65bf8e3dac158a5527a722e7a6b9274a",
        true,
    ),
    (
        "linux",
        "x86_64",
        "netcoredbg-linux-amd64.tar.gz",
        "080eb3b2d2152465f599d3b33d1ee6e747794e11cc0a3773ec689f5e5f2c5afa",
        false,
    ),
    (
        "linux",
        "aarch64",
        "netcoredbg-linux-arm64.tar.gz",
        "065ff49badec8a695dbea2de6ab6a330c774a191e426a217ab8cc05250627ccb",
        false,
    ),
    (
        "macos",
        "aarch64",
        "netcoredbg-osx-arm64.zip",
        "f4fa33b3ff874910cc184b4bb3b9c56d0abdf5c6521cee0b144d7c6e4a6e59ea",
        true,
    ),
];

/// Where the adapters are kept.
pub fn dir() -> PathBuf {
    crate::cli::data_dir().join("debug")
}

/// The archive of codelldb for a system (`std::env::consts::OS` and `ARCH`), when it has one.
pub fn codelldb_archive(os: &str, arch: &str) -> Option<Archive> {
    let (_, _, file, sha256) = CODELLDB_ASSETS
        .iter()
        .find(|(o, a, _, _)| *o == os && *a == arch)?;
    Some(Archive {
        name: "codelldb",
        version: CODELLDB_VERSION,
        url: format!(
            "https://github.com/vadimcn/codelldb/releases/download/v{CODELLDB_VERSION}/{file}"
        ),
        sha256,
        zip: true,
    })
}

/// The DAP server of js-debug: the same archive for every system.
pub fn js_debug_archive() -> Archive {
    Archive {
        name: "js-debug",
        version: JS_DEBUG_VERSION,
        url: format!(
            "https://github.com/microsoft/vscode-js-debug/releases/download/v{JS_DEBUG_VERSION}/js-debug-dap-v{JS_DEBUG_VERSION}.tar.gz"
        ),
        sha256: JS_DEBUG_SHA256,
        zip: false,
    }
}

pub fn debugpy_archive() -> Archive {
    Archive {
        name: "debugpy",
        version: DEBUGPY_VERSION,
        url: DEBUGPY_URL.into(),
        sha256: DEBUGPY_SHA256,
        zip: true,
    }
}

/// The archive of netcoredbg for a system, when Samsung builds one.
pub fn netcoredbg_archive(os: &str, arch: &str) -> Option<Archive> {
    let (_, _, file, sha256, zip) = NETCOREDBG_ASSETS
        .iter()
        .find(|(o, a, _, _, _)| *o == os && *a == arch)?;
    Some(Archive {
        name: "netcoredbg",
        version: NETCOREDBG_VERSION,
        url: format!(
            "https://github.com/Samsung/netcoredbg/releases/download/{NETCOREDBG_VERSION}/{file}"
        ),
        sha256,
        zip: *zip,
    })
}

/// The program of netcoredbg in its unpacked archive.
pub fn netcoredbg_program(home: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "netcoredbg.exe"
    } else {
        "netcoredbg"
    };
    home.join("netcoredbg").join(name)
}

/// The program of netcoredbg, downloaded the first time.
pub fn netcoredbg(progress: &dyn Fn(String)) -> Result<PathBuf, String> {
    let archive = netcoredbg_archive(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| trf!("debugging.adapters.unsupported_system", name = "netcoredbg"))?;
    let marker = netcoredbg_program(Path::new(""));
    let home = ensure(&dir(), &archive, &marker, progress, &download)?;
    make_executable(&home.join("netcoredbg"));
    Ok(netcoredbg_program(&home))
}

/// The program of codelldb in its unpacked `.vsix`.
pub fn codelldb_program(home: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "codelldb.exe"
    } else {
        "codelldb"
    };
    home.join("extension").join("adapter").join(name)
}

/// The script of the DAP server in the unpacked archive of js-debug.
pub fn js_debug_server(home: &Path) -> PathBuf {
    home.join("js-debug").join("src").join("dapDebugServer.js")
}

/// The program of codelldb, downloaded the first time.
pub fn codelldb(progress: &dyn Fn(String)) -> Result<PathBuf, String> {
    let archive = codelldb_archive(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| trf!("debugging.adapters.unsupported_system", name = "codelldb"))?;
    let marker = codelldb_program(Path::new(""));
    let home = ensure(&dir(), &archive, &marker, progress, &download)?;
    make_executable(&home.join("extension").join("adapter"));
    make_executable(&home.join("extension").join("lldb").join("bin"));
    Ok(codelldb_program(&home))
}

/// The script of the DAP server of js-debug, downloaded the first time.
pub fn js_debug(progress: &dyn Fn(String)) -> Result<PathBuf, String> {
    let marker = js_debug_server(Path::new(""));
    let home = ensure(&dir(), &js_debug_archive(), &marker, progress, &download)?;
    Ok(js_debug_server(&home))
}

/// The folder to import debugpy from, its wheel downloaded the first time.
pub fn debugpy(progress: &dyn Fn(String)) -> Result<PathBuf, String> {
    ensure(
        &dir(),
        &debugpy_archive(),
        &debugpy_marker(),
        progress,
        &download,
    )
}

/// A file of debugpy that tells a folder has it.
pub fn debugpy_marker() -> PathBuf {
    Path::new("debugpy").join("adapter").join("__main__.py")
}

/// Brings the file of a URL: given the URL, where to write it, and what to tell the bytes so
/// far and the size with.
pub type Fetch<'a> = &'a dyn Fn(&str, &Path, &dyn Fn(u64, u64)) -> Result<(), String>;

/// The folder of `archive` unpacked under `base`, which has `marker`. It is downloaded with
/// `fetch` and unpacked when it is not there yet.
pub fn ensure(
    base: &Path,
    archive: &Archive,
    marker: &Path,
    progress: &dyn Fn(String),
    fetch: Fetch,
) -> Result<PathBuf, String> {
    let name = archive.name;
    let folder = base.join(name);
    let home = folder.join(archive.version);
    if home.join(marker).is_file() {
        return Ok(home);
    }
    let failed = |e: String| trf!("debugging.adapters.install_failed", name = name, error = e);
    fs::create_dir_all(&folder).map_err(|e| failed(e.to_string()))?;
    let id = std::process::id();
    let file = folder.join(format!(".download-{id}"));
    let staging = folder.join(format!(".staging-{id}"));
    let result = (|| {
        let percent = Cell::new(0);
        progress(trf!(
            "debugging.adapters.downloading",
            name = name,
            percent = 0
        ));
        fetch(&archive.url, &file, &|done, total| {
            let now = (done * 100).checked_div(total).unwrap_or(0).min(100);
            if percent.replace(now) != now {
                progress(trf!(
                    "debugging.adapters.downloading",
                    name = name,
                    percent = now
                ));
            }
        })
        .map_err(|e| trf!("debugging.adapters.download_failed", name = name, error = e))?;
        if sha256(&file).map_err(&failed)? != archive.sha256 {
            return Err(trf!("debugging.adapters.checksum", name = name));
        }
        progress(trf!("debugging.adapters.unpacking", name = name));
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging).map_err(|e| failed(e.to_string()))?;
        unpack(&file, archive.zip, &staging).map_err(&failed)?;
        let _ = fs::remove_dir_all(&home);
        match fs::rename(&staging, &home) {
            // Another window of the IDE may have installed it meanwhile.
            Err(e) if !home.join(marker).is_file() => Err(failed(e.to_string())),
            _ => Ok(()),
        }
    })();
    let _ = fs::remove_file(&file);
    let _ = fs::remove_dir_all(&staging);
    result?;
    if home.join(marker).is_file() {
        Ok(home)
    } else {
        Err(failed(trf!(
            "debugging.adapters.missing_file",
            file = marker.display()
        )))
    }
}

pub(crate) fn download(url: &str, file: &Path, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", "atelier-ide")
        .call()
        .map_err(|e| e.to_string())?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut reader = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024 * 1024)
        .reader();
    let mut out = File::create(file).map_err(|e| e.to_string())?;
    let mut chunk = vec![0; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&chunk[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done, total);
    }
}

/// The SHA-256 of a file, in lower-case hexadecimal.
pub fn sha256(file: &Path) -> Result<String, String> {
    let mut reader = BufReader::new(File::open(file).map_err(|e| e.to_string())?);
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn unpack(archive: &Path, zip: bool, into: &Path) -> Result<(), String> {
    let file = BufReader::new(File::open(archive).map_err(|e| e.to_string())?);
    if !zip {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        tar.set_preserve_permissions(true);
        return tar.unpack(into).map_err(|e| e.to_string());
    }
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        // Names that climb out of the folder are skipped.
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let target = into.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

/// Lets the files of `dir` be run: a `.vsix` does not always keep that.
fn make_executable(dir: &Path) {
    #[cfg(unix)]
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        use std::os::unix::fs::PermissionsExt;
        let path = entry.path();
        if let Ok(meta) = fs::metadata(&path)
            && meta.is_file()
        {
            let mode = meta.permissions().mode();
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(mode | 0o111));
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/install_tests.rs"]
mod tests;
