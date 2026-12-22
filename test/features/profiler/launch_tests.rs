use super::*;

#[test]
fn node_writes_its_cpu_profiles_in_a_folder_of_the_project() {
    let root = Path::new("/p");
    let (line, output) = command_line("node server.js --port 3000", root).unwrap();
    let Output::CpuProfiles(dir) = output else {
        panic!("{output:?}");
    };
    assert!(line.starts_with("node --cpu-prof --cpu-prof-dir="));
    assert!(line.ends_with(" server.js --port 3000"));
    assert!(line.contains(&*dir.to_string_lossy()) || line.contains('\''));
    let (again, _) = command_line("node server.js --port 3000", root).unwrap();
    assert_eq!(line, again, "the same command each time");
}

#[test]
fn npm_passes_the_options_to_node_through_the_environment() {
    let (line, output) = command_line("npm run start", Path::new("/p")).unwrap();
    assert!(matches!(output, Output::CpuProfiles(_)));
    assert!(line.contains("NODE_OPTIONS"));
    assert!(line.contains("npm run start"));
}

#[test]
fn an_unknown_command_is_refused() {
    assert!(command_line("make", Path::new("/p")).is_err());
    assert!(command_line("  ", Path::new("/p")).is_err());
}

#[test]
fn the_largest_cpu_profile_is_the_program() {
    let dir = std::env::temp_dir().join(format!("atelier-cpuprofiles-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.cpuprofile"), "{}").unwrap();
    std::fs::write(dir.join("b.cpuprofile"), "{\"nodes\": []}").unwrap();
    std::fs::write(dir.join("c.txt"), "a longer file that is not a profile").unwrap();
    assert_eq!(largest_profile(&dir), Some(dir.join("b.cpuprofile")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_symbols_of_samply_are_written_next_to_its_profile() {
    assert_eq!(
        symbols_file(Path::new("/t/profile.json.gz")),
        PathBuf::from("/t/profile.json.syms.json")
    );
    assert_eq!(
        browser_command(Path::new("/t/profile.json.gz")),
        "samply load /t/profile.json.gz"
    );
    assert_eq!(
        browser_command(Path::new("/t/my profile.json.gz")),
        "samply load '/t/my profile.json.gz'"
    );
}
