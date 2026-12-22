use super::*;

#[test]
fn profile_files_are_known_by_their_names() {
    assert!(is_profile(Path::new("CPU.20240101.cpuprofile")));
    assert!(is_profile(Path::new("out.speedscope.json")));
    assert!(!is_profile(Path::new("package.json")));
}

#[test]
fn a_file_address_is_a_path() {
    let file = std::env::temp_dir().join(format!("atelier-source-{}.js", std::process::id()));
    std::fs::write(&file, "x").unwrap();
    let text = file.to_string_lossy().replace('\\', "/");
    let address = if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    };
    assert!(source_path(&address).is_some(), "{address}");
    assert!(source_path("node:internal/main").is_none());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn files_run_by_themselves_are_profiled_with_their_runtime() {
    let root = Path::new("/p");
    let (name, command, _) = file_command(Path::new("/p/app.py"), root).unwrap();
    assert_eq!(name, "app.py");
    assert!(command.starts_with("python "));
    assert!(file_command(Path::new("/p/main.rs"), root).is_none());
}

#[test]
fn a_text_powershell_wrote_is_read_in_utf16_or_without_its_mark() {
    let utf16: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain("Samples:".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    assert_eq!(text_of(&utf16).unwrap(), "Samples:");
    assert_eq!(text_of(b"\xef\xbb\xbf{}").unwrap(), "{}");
}
