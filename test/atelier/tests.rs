use super::*;

#[test]
fn the_gitignore_gets_each_entry_once_and_keeps_the_users_lines() {
    let root = std::env::temp_dir().join(format!("atelier-folder-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(dir(&root)).unwrap();
    fs::write(dir(&root).join(".gitignore"), "mes-notes/").unwrap();
    ensure_ignored(&root, "graph/");
    ensure_ignored(&root, "sessions/");
    ensure_ignored(&root, "graph/");
    assert_eq!(
        fs::read_to_string(dir(&root).join(".gitignore")).unwrap(),
        "mes-notes/\ngraph/\nsessions/\n"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_graph_setting_is_remembered_in_the_project_and_nothing_else_is_lost() {
    let root = std::env::temp_dir().join(format!("atelier-config-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    assert_eq!(graph_setting(&root), None, "never asked");
    fs::create_dir_all(dir(&root)).unwrap();
    fs::write(config_path(&root), r#"{"autre": 1}"#).unwrap();
    set_graph_setting(&root, true);
    assert_eq!(graph_setting(&root), Some(true));
    set_graph_setting(&root, false);
    assert_eq!(graph_setting(&root), Some(false));
    assert_eq!(config(&root)["autre"], 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_color_of_the_project_is_kept_and_forgotten_without_losing_the_rest() {
    let root = std::env::temp_dir().join(format!("atelier-color-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    assert_eq!(color(&root), None, "picked by the IDE");
    fs::create_dir_all(dir(&root)).unwrap();
    fs::write(config_path(&root), r##"{"autre": 1, "color": "3f7fe0"}"##).unwrap();
    assert_eq!(color(&root), Some([0x3F, 0x7F, 0xE0]), "written by hand");
    set_color(&root, Some([0xD0, 0x5C, 0x7C]));
    assert_eq!(config(&root)["color"], "#D05C7C");
    assert_eq!(color(&root), Some([0xD0, 0x5C, 0x7C]));
    set_color(&root, None);
    assert_eq!(color(&root), None);
    assert_eq!(config(&root)["autre"], 1);
    for wrong in ["", "#12345", "#12345G", "rouge", "#é2345"] {
        assert_eq!(parse_color(wrong), None, "{wrong}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_icon_of_the_project_is_one_picture_made_small_enough() {
    let root = std::env::temp_dir().join(format!("atelier-icon-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    assert_eq!(icon(&root), None);
    // A large picture, wider than high: kept as a PNG that fits in the square.
    let photo = root.join("Photo.BMP");
    image::RgbaImage::from_pixel(1000, 500, image::Rgba([208, 92, 124, 255]))
        .save(&photo)
        .unwrap();
    set_icon(&root, Some(&photo)).unwrap();
    let png = dir(&root).join("icon.png");
    assert_eq!(icon(&root), Some(png.clone()));
    assert_eq!(image::image_dimensions(&png).unwrap(), (256, 128));
    // A small one keeps its size.
    let small = root.join("small.png");
    image::RgbaImage::new(32, 48).save(&small).unwrap();
    set_icon(&root, Some(&small)).unwrap();
    assert_eq!(image::image_dimensions(&png).unwrap(), (32, 48));
    let vector = root.join("logo.svg");
    fs::write(&vector, "<svg/>").unwrap();
    set_icon(&root, Some(&vector)).unwrap();
    assert_eq!(icon(&root), Some(dir(&root).join("icon.svg")));
    assert!(!png.exists(), "one icon");
    // The icon it already has, chosen again.
    set_icon(&root, Some(&dir(&root).join("icon.svg"))).unwrap();
    assert_eq!(
        fs::read_to_string(dir(&root).join("icon.svg")).unwrap(),
        "<svg/>"
    );
    // Not a picture: the icon stays.
    assert!(set_icon(&root, Some(&root.join("notes.txt"))).is_err());
    fs::write(root.join("broken.png"), "not a png").unwrap();
    assert!(set_icon(&root, Some(&root.join("broken.png"))).is_err());
    assert_eq!(icon(&root), Some(dir(&root).join("icon.svg")), "kept");
    set_icon(&root, None).unwrap();
    assert_eq!(icon(&root), None);
    let _ = fs::remove_dir_all(&root);
}
