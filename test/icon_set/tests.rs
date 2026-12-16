use super::*;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-icons-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The Material Symbols of the Material theme: one for each icon of the interface, light and
/// dark, and none that stands for nothing.
#[test]
fn the_material_theme_draws_every_icon_of_the_interface() {
    let set = "theme/material/icons";
    assert!(has_theme_icons(set));
    assert!(!has_theme_icons("theme/islands/icons"));
    assert!(!has_theme_icons("file"), "only the icons of a theme");
    let icons = theme_icons(set);
    assert_eq!(icons.len(), builtin_theme_icons(set).count());
    let interface = ICONS.iter().filter(|icon| !icon.key.contains('/'));
    for icon in interface {
        let themed = icons
            .get(icon.key)
            .unwrap_or_else(|| panic!("Material has no {}", icon.key));
        let (light, dark) = (
            themed.variant(false).unwrap(),
            themed.variant(true).unwrap(),
        );
        assert_ne!(light.uri, dark.uri, "{}: a picture for each", icon.key);
        assert!(light.uri.starts_with("bytes://icon/theme/material/icons/"));
        // A Material Symbol, not the icon of Atelier.
        assert!(
            std::str::from_utf8(dark.bytes)
                .unwrap()
                .contains("0 -960 960 960")
        );
    }
    assert!(theme_icons("").is_empty(), "the icons of Atelier");
}

/// A folder of a theme of the user: its files stand for the icons of Atelier of their names,
/// by key or by short name; the others are left.
#[test]
fn a_folder_gives_the_icons_of_a_theme_of_the_user() {
    let dir = temp_dir("folder");
    let svg = |fill: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" fill=\"{fill}\"/>");
    std::fs::write(dir.join("search.svg"), svg("#111111")).unwrap();
    std::fs::write(dir.join("search.dark.svg"), svg("#EEEEEE")).unwrap();
    std::fs::write(dir.join("unknownIcon.svg"), svg("#000000")).unwrap();
    std::fs::write(dir.join("notes.txt"), "not an icon").unwrap();
    std::fs::create_dir_all(dir.join("file")).unwrap();
    std::fs::write(dir.join("file/folder.svg"), svg("#222222")).unwrap();
    let set = dir.display().to_string();
    let icons = theme_icons(&set);
    assert_eq!(icons.len(), 2, "search and file/folder");
    let search = icons["search"];
    assert!(
        search
            .variant(false)
            .unwrap()
            .bytes
            .ends_with(b"#111111\"/>")
    );
    assert!(
        search
            .variant(true)
            .unwrap()
            .bytes
            .ends_with(b"#EEEEEE\"/>")
    );
    assert!(
        icons["file/folder"]
            .variant(true)
            .unwrap()
            .uri
            .ends_with("/file/folder.svg")
    );
    // Read again as it was: the same pictures, at the same addresses.
    let again = theme_icons(&set);
    assert_eq!(
        again["search"].variant(true).unwrap().uri,
        search.variant(true).unwrap().uri
    );
    // Changed: another address, so that the picture drawn is the new one.
    std::fs::write(dir.join("search.dark.svg"), svg("#FFFFFF")).unwrap();
    let changed = theme_icons(&set);
    assert_ne!(
        changed["search"].variant(true).unwrap().uri,
        search.variant(true).unwrap().uri
    );
    // A folder that is not there gives nothing.
    assert!(theme_icons(&dir.join("missing").display().to_string()).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
