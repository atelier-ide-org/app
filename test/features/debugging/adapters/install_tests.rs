use super::*;
use std::cell::RefCell;

/// A folder in the temporary one, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("atelier-debug-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("folder");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in files {
        writer.start_file(*name, options).expect("entry");
        writer.write_all(text.as_bytes()).expect("entry");
    }
    writer.finish().expect("zip").into_inner()
}

fn tar_gz_of(files: &[(&str, &str)]) -> Vec<u8> {
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut builder = tar::Builder::new(encoder);
    for (name, text) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, name, text.as_bytes())
            .expect("entry");
    }
    builder.into_inner().expect("tar").finish().expect("gz")
}

fn sha256_of(bytes: &[u8]) -> &'static str {
    let hex: String = (Sha256::digest(bytes).iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    Box::leak(hex.into_boxed_str())
}

fn archive(bytes: &[u8], zip: bool) -> Archive {
    Archive {
        name: "tool",
        version: "1.2.3",
        url: "https://example.invalid/tool".into(),
        sha256: sha256_of(bytes),
        zip,
    }
}

#[test]
fn codelldb_has_an_archive_for_each_system() {
    for (os, arch, file) in [
        ("windows", "x86_64", "codelldb-win32-x64.vsix"),
        ("linux", "x86_64", "codelldb-linux-x64.vsix"),
        ("linux", "aarch64", "codelldb-linux-arm64.vsix"),
        ("linux", "arm", "codelldb-linux-armhf.vsix"),
        ("macos", "x86_64", "codelldb-darwin-x64.vsix"),
        ("macos", "aarch64", "codelldb-darwin-arm64.vsix"),
    ] {
        let archive = codelldb_archive(os, arch).expect(file);
        assert_eq!(
            archive.url,
            format!("https://github.com/vadimcn/codelldb/releases/download/v1.12.3/{file}")
        );
        assert!(archive.zip);
        assert_eq!(archive.sha256.len(), 64);
    }
    assert_eq!(codelldb_archive("windows", "aarch64"), None);
    assert_eq!(codelldb_archive("freebsd", "x86_64"), None);
}

#[test]
fn the_checksums_of_codelldb_differ() {
    let mut sums: Vec<&str> = CODELLDB_ASSETS.iter().map(|a| a.3).collect();
    sums.sort_unstable();
    sums.dedup();
    assert_eq!(sums.len(), CODELLDB_ASSETS.len());
}

#[test]
fn js_debug_and_debugpy_have_one_archive() {
    let js_debug = js_debug_archive();
    assert_eq!(
        js_debug.url,
        "https://github.com/microsoft/vscode-js-debug/releases/download/v1.151.0/js-debug-dap-v1.151.0.tar.gz"
    );
    assert!(!js_debug.zip);
    let debugpy = debugpy_archive();
    assert!(
        debugpy
            .url
            .ends_with("/debugpy-1.8.22-py2.py3-none-any.whl")
    );
    assert!(debugpy.zip);
}

#[test]
fn the_programs_in_the_unpacked_archives() {
    let home = Path::new("home");
    let codelldb = codelldb_program(home);
    assert!(codelldb.starts_with(home.join("extension").join("adapter")));
    assert_eq!(codelldb.file_stem().expect("name"), "codelldb");
    assert_eq!(
        js_debug_server(home),
        home.join("js-debug").join("src").join("dapDebugServer.js")
    );
}

#[test]
fn a_zip_is_downloaded_and_unpacked_once() {
    let base = Folder::new("zip");
    let bytes = zip_of(&[
        ("extension/adapter/tool", "program"),
        ("extension/readme.md", "read me"),
        ("../outside", "no"),
    ]);
    let archive = archive(&bytes, true);
    let marker = Path::new("extension").join("adapter").join("tool");
    let said = RefCell::new(Vec::new());
    let fetched = RefCell::new(Vec::new());
    let fetch = |url: &str, file: &Path, progress: &dyn Fn(u64, u64)| {
        fetched.borrow_mut().push(url.to_string());
        progress(1, 4);
        progress(1, 4);
        progress(4, 4);
        fs::write(file, &bytes).map_err(|e| e.to_string())
    };
    let progress = |text: String| said.borrow_mut().push(text);
    let home = ensure(&base.0, &archive, &marker, &progress, &fetch).expect("installed");
    assert_eq!(home, base.0.join("tool").join("1.2.3"));
    assert_eq!(
        fs::read_to_string(home.join(&marker)).expect("file"),
        "program"
    );
    assert!(home.join("extension").join("readme.md").is_file());
    assert!(!base.0.join("tool").join("outside").exists());
    assert_eq!(
        *said.borrow(),
        [
            "Téléchargement de tool… 0 %",
            "Téléchargement de tool… 25 %",
            "Téléchargement de tool… 100 %",
            "Décompression de tool…"
        ]
    );
    // Nothing is left but the version.
    let left: Vec<_> = fs::read_dir(base.0.join("tool"))
        .expect("folder")
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, ["1.2.3"]);

    let again = ensure(&base.0, &archive, &marker, &progress, &fetch).expect("installed");
    assert_eq!(again, home);
    assert_eq!(fetched.borrow().len(), 1);
}

#[test]
fn a_tar_gz_is_unpacked() {
    let base = Folder::new("tar");
    let bytes = tar_gz_of(&[("js-debug/src/dapDebugServer.js", "server")]);
    let fetch = |_: &str, file: &Path, _: &dyn Fn(u64, u64)| {
        fs::write(file, &bytes).map_err(|e| e.to_string())
    };
    let marker = js_debug_server(Path::new(""));
    let home =
        ensure(&base.0, &archive(&bytes, false), &marker, &|_| {}, &fetch).expect("installed");
    assert_eq!(
        fs::read_to_string(js_debug_server(&home)).expect("file"),
        "server"
    );
}

#[test]
fn a_damaged_download_is_not_installed() {
    let base = Folder::new("damaged");
    let bytes = zip_of(&[("tool", "program")]);
    let fetch = |_: &str, file: &Path, _: &dyn Fn(u64, u64)| {
        fs::write(file, b"something else").map_err(|e| e.to_string())
    };
    let error = ensure(
        &base.0,
        &archive(&bytes, true),
        Path::new("tool"),
        &|_| {},
        &fetch,
    )
    .expect_err("wrong checksum");
    assert_eq!(error, trf!("debugging.adapters.checksum", name = "tool"));
    assert!(!base.0.join("tool").join("1.2.3").exists());
    assert_eq!(
        fs::read_dir(base.0.join("tool")).expect("folder").count(),
        0
    );
}

#[test]
fn a_download_that_fails_says_why() {
    let base = Folder::new("offline");
    let fetch = |_: &str, _: &Path, _: &dyn Fn(u64, u64)| Err("no network".to_string());
    let error = ensure(
        &base.0,
        &archive(b"", true),
        Path::new("tool"),
        &|_| {},
        &fetch,
    )
    .expect_err("offline");
    assert!(
        error.contains("tool") && error.contains("no network"),
        "{error}"
    );
}

#[test]
fn an_archive_without_the_program_is_an_error() {
    let base = Folder::new("empty");
    let bytes = zip_of(&[("readme.md", "read me")]);
    let fetch = |_: &str, file: &Path, _: &dyn Fn(u64, u64)| {
        fs::write(file, &bytes).map_err(|e| e.to_string())
    };
    let error = ensure(
        &base.0,
        &archive(&bytes, true),
        Path::new("tool"),
        &|_| {},
        &fetch,
    )
    .expect_err("no program");
    assert!(error.contains("tool"), "{error}");
}

#[test]
fn netcoredbg_has_an_archive_for_the_systems_samsung_builds() {
    let windows = netcoredbg_archive("windows", "x86_64").expect("windows");
    assert_eq!(
        windows.url,
        "https://github.com/Samsung/netcoredbg/releases/download/3.2.0-1092/netcoredbg-win64.zip"
    );
    assert!(windows.zip);
    let linux = netcoredbg_archive("linux", "aarch64").expect("linux");
    assert!(linux.url.ends_with("/netcoredbg-linux-arm64.tar.gz"));
    assert!(!linux.zip);
    assert!(netcoredbg_archive("macos", "aarch64").is_some());
    assert_eq!(netcoredbg_archive("macos", "x86_64"), None);
    let mut sums: Vec<&str> = NETCOREDBG_ASSETS.iter().map(|a| a.3).collect();
    sums.sort_unstable();
    sums.dedup();
    assert_eq!(sums.len(), NETCOREDBG_ASSETS.len());
    assert!(sums.iter().all(|s| s.len() == 64));
    let program = netcoredbg_program(Path::new("home"));
    assert!(program.starts_with(Path::new("home").join("netcoredbg")));
}
