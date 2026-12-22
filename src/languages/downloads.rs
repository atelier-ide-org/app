//! The language servers the IDE downloads itself (taplo, kotlin-language-server): from their
//! releases, into its own folder (`~/.atelier/lsp/<name>/<version>`), each file checked against the
//! SHA-256 written in the code, as the debug adapters are.

use crate::features::debugging::adapters::install::{self, Archive};
use crate::languages::javascript::server::{find_in, managed_dir};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// A program on the PATH, by one of its names (`.exe`, `.cmd` and `.bat` on Windows).
pub fn on_path(names: &[&str]) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    names.iter().find_map(|name| {
        std::env::split_paths(&paths)
            .find_map(|dir| find_in(&dir, name).or_else(|| plain(&dir, name)))
    })
}

/// A program without an extension (a shell script on Linux and macOS).
fn plain(dir: &Path, name: &str) -> Option<PathBuf> {
    let path = dir.join(name);
    (!cfg!(windows) && path.is_file()).then_some(path)
}

/// The folder of an archive unpacked in the IDE's folder of servers, which has `marker`;
/// downloaded and checked the first time.
pub fn ensure(archive: &Archive, marker: &Path) -> Result<PathBuf, String> {
    install::ensure(&managed_dir(), archive, marker, &|_| {}, &install::download)
}

/// Where a program shipped as one gzipped file (`taplo-linux-x86_64.gz`) is kept.
pub fn gz_program(name: &str, version: &str) -> PathBuf {
    managed_dir().join(name).join(version).join(name)
}

/// A program shipped as one gzipped file: downloaded, checked, unpacked and made executable the
/// first time.
pub fn ensure_gz(
    name: &'static str,
    version: &str,
    url: &str,
    sha256: &str,
) -> Result<PathBuf, String> {
    let program = gz_program(name, version);
    if program.is_file() {
        return Ok(program);
    }
    let failed = |e: String| trf!("debugging.adapters.install_failed", name = name, error = e);
    let folder = program.parent().unwrap_or(Path::new(".")).to_path_buf();
    fs::create_dir_all(&folder).map_err(|e| failed(e.to_string()))?;
    let file = folder.join(format!(".download-{}", std::process::id()));
    let result = (|| {
        install::download(url, &file, &|_, _| {})
            .map_err(|e| trf!("debugging.adapters.download_failed", name = name, error = e))?;
        if install::sha256(&file).map_err(&failed)? != sha256 {
            return Err(trf!("debugging.adapters.checksum", name = name));
        }
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(fs::File::open(&file).map_err(|e| failed(e.to_string()))?)
            .read_to_end(&mut bytes)
            .map_err(|e| failed(e.to_string()))?;
        let staging = folder.join(format!(".{name}-{}", std::process::id()));
        fs::write(&staging, bytes).map_err(|e| failed(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&staging, fs::Permissions::from_mode(0o755));
        }
        fs::rename(&staging, &program).map_err(|e| failed(e.to_string()))
    })();
    let _ = fs::remove_file(&file);
    result.map(|()| program)
}

/// The archive of a release, for [`ensure`].
pub fn archive(
    name: &'static str,
    version: &'static str,
    url: String,
    sha256: &'static str,
) -> Archive {
    Archive {
        name,
        version,
        url,
        sha256,
        zip: true,
    }
}
