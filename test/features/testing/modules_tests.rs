use super::*;

#[test]
fn the_modules_of_this_package_have_their_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let package = crate::plugins::builtins::cargo::read_package(root, root).expect("package");
    let all = of_package(&package);
    let of = |name: &str| {
        let path: Vec<&str> = name.split("::").collect();
        all.iter()
            .find(|m| m.path == path)
            .unwrap_or_else(|| panic!("no module {name}"))
    };
    let here = of("features::testing::modules::tests");
    assert_eq!(
        here.file,
        root.join("test/features/testing/modules_tests.rs"),
        "`#[path]` is followed, without its `..`"
    );
    assert_eq!(here.target[0], "--bin");
    assert_eq!(
        of("features::testing::modules").file,
        root.join("src/features/testing/modules.rs")
    );
    assert_eq!(of("features").file, root.join("src/features/mod.rs"));
}

#[test]
fn a_path_loses_its_dots() {
    assert_eq!(
        normalize(Path::new("a/b/../../c/./d.rs")),
        Path::new("c/d.rs")
    );
}
