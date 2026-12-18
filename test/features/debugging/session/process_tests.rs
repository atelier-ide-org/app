use super::*;

#[test]
fn a_character_cut_by_a_read_waits_for_its_end() {
    let bytes = "héllo €".as_bytes();
    let mut pending = bytes[..2].to_vec();
    assert_eq!(decode(&mut pending), "h");
    pending.extend(&bytes[2..8]);
    assert_eq!(decode(&mut pending), "éllo ");
    pending.extend(&bytes[8..]);
    assert_eq!(decode(&mut pending), "€");
    assert!(pending.is_empty());
}

#[test]
fn bytes_that_are_no_text_are_replaced() {
    let mut pending = vec![b'a', 0xff, b'b'];
    assert_eq!(decode(&mut pending), "a\u{fffd}b");
    assert!(pending.is_empty());
}

#[test]
fn a_program_is_looked_for_on_the_path_given() {
    let dir = std::env::temp_dir().join(format!("atelier-debug-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    std::fs::write(dir.join("tool.cmd"), "").expect("file");
    let search = dir.to_string_lossy().into_owned();
    let found = resolve(Path::new("tool"), Some(&search));
    if cfg!(windows) {
        assert_eq!(found, dir.join("tool.cmd"));
    } else {
        assert_eq!(found, Path::new("tool"));
    }
    assert_eq!(resolve(Path::new("tool"), None), Path::new("tool"));
    let full = dir.join("other.exe");
    assert_eq!(resolve(&full, Some(&search)), full);
    let _ = std::fs::remove_dir_all(&dir);
}
