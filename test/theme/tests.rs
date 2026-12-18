use super::*;

fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn islands_dark() -> Theme {
    builtin()[0].1
}

fn dark() -> Theme {
    builtin()[1].1
}

fn islands_light() -> Theme {
    builtin()[2].1
}

/// The files of `src/themes/builtin`: read without a complaint, complete, and at the places
/// the settings of the users know them by.
#[test]
fn the_themes_of_atelier_are_read_from_their_files() {
    let names: Vec<&str> = builtin().iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names[..3],
        ["Islands Dark", "Islands Classic Dark", "Islands Light"],
        "the ones an older Atelier knows, at their places"
    );
    for name in [
        "Islands Dracula",
        "Islands Dark High Contrast",
        "Material Dark",
        "Material Light",
        "Material Dracula",
        "Cuboid Dark",
        "Cuboid Light",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    assert_eq!((default_index(true), default_index(false)), (0, 2));
    // Material: its own colors and its own shapes, the light one over the dark one.
    let by_name = |name: &str| named(builtin(), name).unwrap();
    let (material, material_light) = (by_name("Material Dark"), by_name("Material Light"));
    assert!(material.dark && !material_light.dark);
    assert_eq!(material.accent, hex(0xD0BCFF));
    assert_eq!(material_light.accent, hex(0x6750A4));
    let c = material_light.components;
    assert_eq!(
        (c.button.radius, c.window.radius, c.row.radius),
        (16.0, 28.0, 0.0)
    );
    assert_eq!(
        material_light.paint(c.primary_button.text),
        material_light.island
    );
    assert_eq!(
        material_light.paint(c.primary_button.background),
        hex(0x6750A4)
    );
    // Cuboid: no rounding anywhere.
    for (component, props) in by_name("Cuboid Dark").components.values() {
        for (prop, value, _) in props {
            if prop.ends_with("radius") {
                assert_eq!(value, 0.0, "{component}.{prop}");
            }
        }
    }
    assert!(islands_dark().dark && dark().dark && !islands_light().dark);
    assert_eq!(islands_dark().island, hex(0x191A1C));
    assert_eq!(islands_dark().syntax.keyword, hex(0xCF8E6D));
    assert_eq!(islands_dark().terminal[9], hex(0xF14C4C));
    assert_eq!(islands_light().text, hex(0x000000));
    assert_eq!(islands_light().syntax.string, hex(0x067D17));
    assert_eq!(islands_light().terminal[15], hex(0xA5A5A5));
    // Dark only says what differs from Islands Dark.
    assert_eq!(
        dark(),
        Theme {
            frame: hex(0x2B2D30),
            island: hex(0x1E1F22),
            popup: hex(0x2B2D30),
            border: hex(0x43454A),
            separator: hex(0x393B40),
            hover: hex(0x393B40),
            pressed: hex(0x43454A),
            selection_inactive: hex(0x393B40),
            tool_open: hex(0x43454A),
            accent: hex(0x3574F0),
            caret_row: hex(0x26282E),
            field: hex(0x1E1F22),
            diff_empty: hex(0x26272A),
            ..islands_dark()
        }
    );
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-theme-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn colors_are_read_and_written_as_hex() {
    assert_eq!(parse_color("#3871E1"), Some(hex(0x3871E1)));
    assert_eq!(parse_color(" #abc "), Some(hex(0xAABBCC)));
    assert_eq!(
        parse_color("#11223380"),
        Some(Color32::from_rgba_unmultiplied(0x11, 0x22, 0x33, 0x80))
    );
    for wrong in ["3871E1", "#12", "#12345", "#GGGGGG", "red", ""] {
        assert_eq!(parse_color(wrong), None, "{wrong}");
    }
    assert_eq!(format_color(hex(0x0A7AFF)), "#0A7AFF");
    let translucent = Color32::from_rgba_unmultiplied(0xFF, 0x00, 0x80, 0x40);
    assert_eq!(format_color(translucent), "#FF008040");
    assert_eq!(parse_color(&format_color(translucent)), Some(translucent));
}

#[test]
fn a_file_only_says_what_differs_from_its_base() {
    let parsed = parse(
        r##"{
            "name": "Midnight",
            "base": "islands light",
            "colors": { "accent": "#7C5CFF" },
            "syntax": { "keyword": "#FF79C6" },
            "terminal": { "red": "#FF5555", "bright_white": "#FAFAFA" }
        }"##,
        "file",
    )
    .unwrap();
    assert_eq!(parsed.name, "Midnight");
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    let expected = Theme {
        accent: hex(0x7C5CFF),
        syntax: Syntax {
            keyword: hex(0xFF79C6),
            ..islands_light().syntax
        },
        terminal: {
            let mut terminal = islands_light().terminal;
            terminal[1] = hex(0xFF5555);
            terminal[15] = hex(0xFAFAFA);
            terminal
        },
        ..islands_light()
    };
    assert_eq!(parsed.theme, expected);
}

#[test]
fn a_file_without_a_base_starts_dark_or_light_and_takes_the_name_of_its_file() {
    let night = parse("{}", "night").unwrap();
    assert_eq!(
        (night.name.as_str(), night.theme),
        ("night", islands_dark())
    );
    let light = parse(r#"{"dark": false, "name": "  "}"#, "day").unwrap();
    assert_eq!((light.name.as_str(), light.theme), ("day", islands_light()));
    // `dark` only says which icons and shadows go with the colors of the base.
    let mixed = parse(r#"{"base": "Islands Classic Dark", "dark": false}"#, "x").unwrap();
    assert_eq!(
        mixed.theme,
        Theme {
            dark: false,
            ..dark()
        }
    );
}

#[test]
fn what_a_file_gets_wrong_is_said_and_the_rest_is_kept() {
    let parsed = parse(
        r##"{
            "colors": { "accent": "blue", "acent": "#000000", "island": "#101014" },
            "syntax": ["#FFFFFF"],
            "terminal": { "pink": "#FF00FF" },
            "sounds": {}
        }"##,
        "x",
    )
    .unwrap();
    assert_eq!(parsed.theme.island, hex(0x101014));
    assert_eq!(
        parsed.theme.accent,
        islands_dark().accent,
        "kept from the base"
    );
    let warnings = parsed.warnings.join("\n");
    assert_eq!(parsed.warnings.len(), 5, "{warnings}");
    for part in [
        "colors.accent",
        "colors.acent",
        "syntax",
        "terminal.pink",
        "sounds",
    ] {
        assert!(warnings.contains(part), "{part} in {warnings}");
    }
    // Not a theme at all.
    assert!(parse("{", "x").is_err());
    assert!(parse("[]", "x").is_err());
    assert!(parse(r#"{"base": "Solarized"}"#, "x").is_err());
}

/// The components keep today's look in the themes of Atelier, and a file changes the shape,
/// the size and the colors of one of them without touching the others.
#[test]
fn a_file_changes_the_components_one_property_at_a_time() {
    let dark = islands_dark();
    let c = dark.components;
    assert_eq!((c.button.radius, c.button.height), (5.0, 28.0));
    assert_eq!(c.button.background, Paint::Color(Color32::TRANSPARENT));
    assert_eq!(c.primary_button.background, Paint::Ref("accent"));
    assert_eq!(dark.paint(c.primary_button.background), dark.accent);
    assert_eq!(
        (c.tab.radius, c.island.radius, c.window.radius),
        (6.0, 10.0, 10.0)
    );
    assert_eq!(
        (c.scrollbar.opacity, c.scrollbar.opacity_hover),
        (0.22, 0.42)
    );
    // The light theme only changes its shadows.
    let light = islands_light().components;
    assert_eq!(
        light.window.shadow,
        Paint::Color(Color32::from_black_alpha(40))
    );
    assert_eq!(
        Components {
            menu: c.menu,
            window: c.window,
            ..light
        },
        c
    );

    let parsed = parse(
        r##"{
            "colors": { "accent": "#FF0080" },
            "components": {
                "button": { "radius": 14, "background": "accent", "text": "#FFFFFF" },
                "checkbox": { "size": 20.5 },
                "tab": { "border_active": "#11223380" }
            }
        }"##,
        "x",
    )
    .unwrap();
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    let theme = parsed.theme;
    let changed = theme.components;
    assert_eq!(changed.button.radius, 14.0);
    assert_eq!(changed.button.height, c.button.height, "kept from the base");
    assert_eq!(theme.paint(changed.button.background), hex(0xFF0080));
    assert_eq!(theme.paint(changed.button.text), Color32::WHITE);
    assert_eq!(changed.checkbox.size, 20.5);
    assert_eq!(
        theme.paint(changed.tab.border_active),
        Color32::from_rgba_unmultiplied(0x11, 0x22, 0x33, 0x80)
    );
    assert_eq!(changed.menu, c.menu);
    // A component that names a color of the interface follows it when the theme changes it.
    assert_eq!(
        theme.paint(changed.primary_button.background),
        hex(0xFF0080)
    );
    assert_eq!(theme.paint(changed.checkbox.checked), hex(0xFF0080));
}

#[test]
fn what_a_file_gets_wrong_about_a_component_is_said() {
    let parsed = parse(
        r##"{
            "components": {
                "button": { "radius": "big", "height": -4, "colour": "#FFFFFF", "border": "acent" },
                "slider": { "radius": 2 },
                "tab": 6,
                "row": { "radius": 9 }
            }
        }"##,
        "x",
    )
    .unwrap();
    let warnings = parsed.warnings.join("\n");
    assert_eq!(parsed.warnings.len(), 6, "{warnings}");
    for part in [
        "components.button.radius",
        "components.button.height",
        "components.button.colour",
        "components.button.border",
        "components.slider.radius",
        "components.tab",
    ] {
        assert!(warnings.contains(part), "{part} in {warnings}");
    }
    let c = parsed.theme.components;
    assert_eq!(
        c.button,
        islands_dark().components.button,
        "nothing wrong kept"
    );
    assert_eq!(c.row.radius, 9.0, "the rest of the file is read");
    assert!(parse(r#"{"components": []}"#, "x").unwrap().warnings.len() == 1);
}

/// The line the debugged program is stopped at: IntelliJ's blue, told apart from the editor,
/// the caret line and the selection in every color scheme.
#[test]
fn every_color_scheme_has_the_color_of_the_execution_line() {
    assert_eq!(islands_dark().execution_row, hex(0x2D6099));
    assert_eq!(dark().execution_row, hex(0x2D6099), "from its base");
    assert_eq!(islands_light().execution_row, hex(0xC5DFFC));
    let luma = |c: Color32| 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    for (name, theme) in builtin() {
        let row = theme.execution_row;
        for other in [theme.island, theme.caret_row, theme.text_selection] {
            assert_ne!(row, other, "{name}");
        }
        assert!(row.b() > row.r(), "{name}: blue");
        // The text of the code is read on it.
        let contrast = (luma(theme.syntax.text) - luma(row)).abs();
        assert!(contrast > 80.0, "{name}: {contrast}");
    }
    // A theme of the user says its own, or takes the one of its base.
    let own = parse(r##"{"colors": {"execution_row": "#123456"}}"##, "x").unwrap();
    assert!(own.warnings.is_empty(), "{:?}", own.warnings);
    assert_eq!(own.theme.execution_row, hex(0x123456));
    let based = parse(r#"{"base": "Islands Light"}"#, "x").unwrap();
    assert_eq!(based.theme.execution_row, hex(0xC5DFFC));
    assert!(to_json("x", &islands_dark()).contains(r##""execution_row": "#2D6099""##));
}

#[test]
fn every_theme_of_atelier_comes_back_from_its_file() {
    for (name, theme) in builtin() {
        let text = to_json(name, theme);
        let parsed = parse(&text, "file").unwrap();
        assert!(parsed.warnings.is_empty(), "{name}: {:?}", parsed.warnings);
        assert_eq!(parsed.name, *name);
        assert_eq!(parsed.theme, *theme, "{name}");
        // Every color is in the file, for the user to change.
        let json: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            json["colors"].as_object().unwrap().len(),
            theme.values().len()
        );
        assert_eq!(json["syntax"].as_object().unwrap().len(), 13);
        assert_eq!(json["terminal"].as_object().unwrap().len(), 16);
    }
}

#[test]
fn the_themes_of_a_folder_join_those_of_atelier() {
    let dir = temp_dir("load");
    fs::write(
        dir.join("b-midnight.json"),
        r##"{"name": "Midnight", "colors": {"island": "#101014"}}"##,
    )
    .unwrap();
    fs::write(dir.join("a-broken.json"), "{").unwrap();
    // The name of a theme of Atelier, and of another file: the first one keeps it.
    fs::write(
        dir.join("c-copy.json"),
        r#"{"name": "islands classic dark"}"#,
    )
    .unwrap();
    fs::write(dir.join("d-copy.json"), r#"{"name": "MIDNIGHT"}"#).unwrap();
    fs::write(dir.join("notes.txt"), "not a theme").unwrap();
    let themes = Themes::load(&dir);
    let names: Vec<&str> = themes.list.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names[..2], ["Islands Dark", "Islands Classic Dark"]);
    assert_eq!(names[builtin().len()..], ["Midnight"]);
    assert_eq!(themes.get("midnight").unwrap().island, hex(0x101014));
    assert_eq!(
        themes.entry("Midnight").unwrap().file,
        Some(dir.join("b-midnight.json"))
    );
    assert!(themes.entry("Islands Classic Dark").unwrap().file.is_none());
    let files: Vec<_> = themes
        .problems
        .iter()
        .map(|(file, _)| file.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, ["a-broken.json", "c-copy.json", "d-copy.json"]);
    // A folder that is not there has no theme and no problem.
    let none = Themes::load(&dir.join("nope"));
    assert_eq!(none.list.len(), builtin().len());
    assert!(none.problems.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_changed_folder_is_noticed() {
    let dir = temp_dir("outdated");
    let themes = Themes::load(&dir);
    assert!(!themes.outdated(&dir));
    fs::write(dir.join("one.json"), "{}").unwrap();
    assert!(themes.outdated(&dir), "a new file");
    let themes = Themes::load(&dir);
    assert!(!themes.outdated(&dir));
    fs::write(dir.join("one.json"), r#"{"name": "Another"}"#).unwrap();
    assert!(themes.outdated(&dir), "a file written again");
    let themes = Themes::load(&dir);
    fs::remove_file(dir.join("one.json")).unwrap();
    assert!(themes.outdated(&dir), "a file removed");
    let _ = fs::remove_dir_all(&dir);
}

/// A theme of Atelier comes in color schemes: the shapes are those of the theme, the colors
/// those of the scheme.
#[test]
fn a_theme_of_atelier_comes_in_its_color_schemes() {
    let themes = Themes::builtin();
    assert_eq!(themes.groups(), ["Islands", "Material", "Cuboid"]);
    let entry = themes.entry("islands dracula").unwrap();
    assert_eq!(
        (entry.group.as_str(), entry.scheme.as_str()),
        ("Islands", "Dracula")
    );
    let dracula = entry.theme;
    assert_eq!(dracula.components, islands_dark().components);
    assert_eq!(dracula.island, hex(0x282A36));
    assert_eq!(dracula.syntax.keyword, hex(0xFF79C6));
    assert_eq!(dracula.terminal[1], hex(0xFF5555));
    // What a scheme does not say is from the dark or the light scheme of its theme.
    assert_eq!(dracula.added, islands_dark().added);
    let material = themes.get("Material Dracula").unwrap();
    assert_eq!(material.island, dracula.island);
    assert_eq!(material.added, themes.get("Material Dark").unwrap().added);
    assert_eq!(material.components.button.radius, 16.0);
    // Another theme keeps the scheme, or one as dark or as light when it lacks it.
    assert_eq!(
        themes.in_group("Material", "Islands Nord"),
        Some("Material Nord")
    );
    assert_eq!(
        themes.in_group("Cuboid", "Islands Classic Dark"),
        Some("Cuboid Dark")
    );
    assert_eq!(themes.in_group("Material", "Gone"), Some("Material Dark"));
    assert_eq!(themes.in_group("Gone", "Islands Dark"), None);
}

#[test]
fn the_choice_follows_the_system_or_names_a_theme() {
    let dir = temp_dir("resolve");
    fs::write(dir.join("day.json"), r##"{"name": "Day", "dark": false}"##).unwrap();
    let themes = Themes::load(&dir);
    let mut choice = Choice {
        name: "Islands Classic Dark".into(),
        light: "Day".into(),
        ..Choice::default()
    };
    assert_eq!(
        themes.resolve(&choice, Some(false)),
        dark(),
        "named: no system"
    );
    choice.follow_system = true;
    assert_eq!(themes.resolve(&choice, Some(false)), islands_light());
    assert_eq!(themes.wanted(&choice, Some(false)), "Day");
    assert_eq!(themes.resolve(&choice, Some(true)), islands_dark());
    assert_eq!(
        themes.resolve(&choice, None),
        islands_dark(),
        "dark when unknown"
    );
    // A theme whose file is gone: the default one of that kind.
    let gone = Themes::builtin();
    assert_eq!(gone.resolve(&choice, Some(false)), islands_light());
    choice.follow_system = false;
    choice.name = "Day".into();
    assert_eq!(gone.resolve(&choice, None), islands_dark());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_new_theme_gets_a_free_name_and_a_free_file() {
    let dir = temp_dir("create").join("themes");
    let themes = Themes::load(&dir);
    assert_eq!(themes.free_name("Mon thème"), "Mon thème");
    assert_eq!(themes.free_name("islands dark"), "islands dark 2");
    let first = create(&dir, "Mon thème", &islands_light()).unwrap();
    assert_eq!(first, dir.join("mon-thème.json"));
    let themes = Themes::load(&dir);
    assert!(themes.problems.is_empty(), "{:?}", themes.problems);
    assert_eq!(themes.get("Mon thème"), Some(islands_light()));
    let name = themes.free_name("Mon thème");
    assert_eq!(name, "Mon thème 2");
    // The same file name again: the first file is not replaced.
    let second = create(&dir, "Mon thème", &dark()).unwrap();
    assert_eq!(second, dir.join("mon-thème-2.json"));
    assert_eq!(
        create(&dir, " /?* ", &dark()).unwrap(),
        dir.join("theme.json")
    );
    assert_eq!(
        fs::read_to_string(&first).unwrap(),
        to_json("Mon thème", &islands_light())
    );
    let _ = fs::remove_dir_all(dir.parent().unwrap());
}

/// Material comes with the monospaced font of Google and its Material Symbols; the other
/// themes of Atelier leave the fonts of the settings and the icons of Atelier.
#[test]
fn a_theme_of_atelier_may_have_its_fonts_and_its_icons() {
    for (name, theme) in builtin() {
        if name.starts_with("Material ") {
            assert_eq!(
                (theme.font, theme.code_font, theme.icons),
                ("", "Roboto Mono", "theme/material/icons"),
                "{name}"
            );
        } else {
            assert_eq!(
                (theme.font, theme.code_font, theme.icons),
                ("", "", ""),
                "{name}"
            );
        }
    }
    assert_eq!(builtin_icons("material"), Some("theme/material/icons"));
    assert_eq!(builtin_icons("Islands"), Some(""));
    assert_eq!(builtin_icons("Midnight"), None);
}

#[test]
fn a_file_names_its_fonts_and_the_folder_of_its_icons() {
    let dir = temp_dir("look");
    fs::create_dir_all(dir.join("midnight-icons")).unwrap();
    let folder = dir
        .join("midnight-icons")
        .display()
        .to_string()
        .replace('\\', "/");
    let read = |text: &str| parse_in(text, "file", &dir).unwrap();
    let parsed = read(
        r#"{"fonts": {"interface": " Inter ", "code": "JetBrains Mono"}, "icons": "midnight-icons"}"#,
    );
    assert_eq!(parsed.warnings, Vec::<String>::new());
    let theme = parsed.theme;
    assert_eq!((theme.font, theme.code_font), ("Inter", "JetBrains Mono"));
    assert_eq!(theme.icons, folder);
    // The icons of a theme of Atelier by its name, and its look through the base.
    let parsed = read(r#"{"icons": "Material"}"#);
    assert_eq!(parsed.warnings, Vec::<String>::new());
    assert_eq!(parsed.theme.icons, "theme/material/icons");
    assert_eq!(parsed.theme.code_font, "");
    let parsed = read(r#"{"base": "Material Dark", "fonts": {"interface": "Inter"}}"#);
    let theme = parsed.theme;
    assert_eq!(
        (theme.font, theme.code_font, theme.icons),
        ("Inter", "Roboto Mono", "theme/material/icons")
    );
    // And back to the fonts of the settings and to the icons of Atelier.
    let parsed = read(r#"{"base": "Material Dark", "fonts": {"code": ""}, "icons": ""}"#);
    assert_eq!(parsed.warnings, Vec::<String>::new());
    assert_eq!((parsed.theme.code_font, parsed.theme.icons), ("", ""));
    // What is wrong is said, and the rest is kept.
    let parsed = read(
        r#"{"base": "Material Dark", "fonts": {"code": 12, "title": "Inter"}, "icons": "../elsewhere"}"#,
    );
    assert_eq!(parsed.warnings.len(), 3, "{:?}", parsed.warnings);
    assert_eq!(
        (parsed.theme.code_font, parsed.theme.icons),
        ("Roboto Mono", "theme/material/icons")
    );
    let parsed = read(r#"{"fonts": "Inter", "icons": "no-such-folder"}"#);
    assert_eq!(parsed.warnings.len(), 2, "{:?}", parsed.warnings);
    assert_eq!((parsed.theme.font, parsed.theme.icons), ("", ""));
    let _ = fs::remove_dir_all(&dir);
}

/// A font that is neither of Atelier nor installed is said, and the font of the settings stays.
#[test]
fn a_font_that_is_not_there_leaves_the_one_of_the_settings() {
    let dir = temp_dir("fonts");
    fs::write(
        dir.join("a.json"),
        r#"{"name": "A", "fonts": {"interface": "No Such Font 12345", "code": "Roboto Mono"}}"#,
    )
    .unwrap();
    let themes = Themes::load(&dir);
    let theme = themes.get("A").unwrap();
    assert_eq!((theme.font, theme.code_font), ("", "Roboto Mono"));
    assert_eq!(themes.problems.len(), 1, "{:?}", themes.problems);
    assert!(themes.problems[0].1.contains("No Such Font 12345"));
    // The fonts the theme is drawn with: its own, unless the user keeps theirs.
    let mut chosen = crate::ui::Fonts::default();
    let drawn = chosen.with_theme(&theme);
    assert_eq!(
        (drawn.interface.as_str(), drawn.code.as_str()),
        ("Source Sans 3", "Roboto Mono")
    );
    chosen.from_theme = false;
    assert_eq!(chosen.with_theme(&theme), chosen);
    assert_eq!(chosen.with_theme(&islands_dark()), chosen);
    let _ = fs::remove_dir_all(&dir);
}

/// The icons of a folder are part of what is watched: a theme is drawn again when one changes.
#[test]
fn the_icons_of_a_theme_are_watched() {
    let dir = temp_dir("icons-watched");
    fs::create_dir_all(dir.join("mine/file")).unwrap();
    fs::write(dir.join("a.json"), r#"{"name": "A", "icons": "mine"}"#).unwrap();
    let themes = Themes::load(&dir);
    assert_eq!(themes.problems, Vec::new());
    assert!(!themes.outdated(&dir));
    fs::write(dir.join("mine/file/folder.svg"), "<svg/>").unwrap();
    assert!(themes.outdated(&dir));
    let _ = fs::remove_dir_all(&dir);
}

/// A new theme starts with the fonts and the icons of the one it is made from.
#[test]
fn the_fonts_and_the_icons_come_back_from_a_file() {
    let material = named(builtin(), "Material Dark").unwrap();
    let text = to_json("Mine", &material);
    let parsed = parse(&text, "file").unwrap();
    assert_eq!(parsed.warnings, Vec::<String>::new());
    assert_eq!(parsed.theme, material);
    let json: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["icons"], "Material");
    assert_eq!(json["fonts"]["code"], "Roboto Mono");
    assert_eq!(json["fonts"]["interface"], "");
    // The icons of a folder of the themes, by the name of the folder.
    let mut mine = material;
    mine.icons = intern(&format!(
        "{}/mine/icons",
        dir().display().to_string().replace('\\', "/")
    ));
    let json: Value = serde_json::from_str(&to_json("Mine", &mine)).unwrap();
    assert_eq!(json["icons"], "mine/icons");
}
