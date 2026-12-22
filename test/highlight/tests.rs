use super::*;

static DARK: std::sync::LazyLock<Scheme> =
    std::sync::LazyLock::new(|| crate::theme::builtin()[0].1.syntax);

/// The colors follow the theme: another one colors the same code otherwise, and the editor
/// knows its highlighter is outdated.
#[test]
fn the_colors_are_those_of_the_theme() {
    let lines = ["fn main() {}"];
    let custom = Scheme {
        keyword: Color32::from_rgb(1, 2, 3),
        ..*DARK
    };
    let mut h = Incremental::new("rs", &custom);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        1,
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 0, lines[0], "fn"), custom.keyword);
    assert_eq!(color_at(&mut h, 0, lines[0], "main"), DARK.function);
    assert!(h.outdated("rs", &DARK));
    assert!(!h.outdated("rs", &custom));
}

fn color_at(h: &mut Incremental, line: usize, text: &str, needle: &str) -> Color32 {
    let start = text.find(needle).unwrap();
    h.line(line, text)
        .unwrap()
        .spans
        .iter()
        .find(|(r, _)| r.contains(&start))
        .unwrap()
        .1
}

#[test]
fn keywords_strings_and_comments_use_intellij_colors() {
    let lines = ["fn main() {", "    let s = \"x\"; // c", "}"];
    let mut h = Incremental::new("rs", &DARK);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        3,
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 0, lines[0], "fn"), DARK.keyword);
    assert_eq!(color_at(&mut h, 0, lines[0], "main"), DARK.function);
    assert_eq!(color_at(&mut h, 1, lines[1], "\"x\""), DARK.string);
    assert_eq!(color_at(&mut h, 1, lines[1], "// c"), DARK.comment);
}

#[test]
fn edits_recompute_from_the_edited_line_only() {
    let mut lines: Vec<String> = (0..200).map(|i| format!("let a{i} = {i};")).collect();
    let mut h = Incremental::new("rs", &DARK);
    let snapshot = |lines: &Vec<String>| {
        let lines = lines.clone();
        move |i: usize| lines.get(i).cloned()
    };
    assert!(h.advance(snapshot(&lines), 200, Duration::from_secs(5)));
    // Opening a block comment on line 100 changes the colors of the lines after it.
    lines[100] = "/* début".into();
    h.invalidate_from(100);
    assert_eq!(
        h.lines.len(),
        96,
        "restarts at the checkpoint before the edit"
    );
    assert!(h.advance(snapshot(&lines), 200, Duration::from_secs(5)));
    let line = lines[150].clone();
    let colors: Vec<_> = h
        .line(150, &line)
        .unwrap()
        .spans
        .iter()
        .map(|s| s.1)
        .collect();
    assert!(colors.iter().all(|&c| c == DARK.comment));
    // A line changed behind the highlighter's back is detected.
    assert!(h.line(10, "autre texte").is_none());
    assert_eq!(h.lines.len(), 0);
}

#[test]
fn work_stops_at_the_time_budget() {
    let mut h = Incremental::new("rs", &DARK);
    let lines = |i: usize| (i < 100_000).then(|| format!("let x{i} = \"{i}\";"));
    assert!(!h.advance(lines, 100_000, Duration::from_millis(5)));
    assert!(h.lines.len() < 100_000);
    assert!(Incremental::new("txt", &DARK).advance(|_| None, 10, Duration::ZERO));
}

/// The color of the first `needle` of the line, the text color where nothing colors it.
fn shown_at(h: &mut Incremental, line: usize, text: &str, needle: &str) -> Color32 {
    let start = text.find(needle).unwrap();
    h.line(line, text)
        .unwrap()
        .spans
        .iter()
        .find(|(r, _)| r.contains(&start))
        .map_or(DARK.text, |(_, c)| *c)
}

#[test]
fn the_code_of_a_template_string_is_colored_as_code() {
    let line = r#"log(`${project.name} : ${project.languages.join(", ")}`);"#;
    for language in ["js", "ts"] {
        let mut h = Incremental::new(language, &DARK);
        assert!(h.advance(
            |i| (i == 0).then(|| line.to_string()),
            1,
            Duration::from_secs(5)
        ));
        // The text of the template is a string, the code between `${` and `}` is not.
        assert_eq!(shown_at(&mut h, 0, line, " : "), DARK.string, "{language}");
        assert_eq!(
            shown_at(&mut h, 0, line, "project"),
            DARK.text,
            "{language}"
        );
        assert_eq!(
            shown_at(&mut h, 0, line, "join"),
            DARK.function,
            "{language}"
        );
        assert_eq!(
            shown_at(&mut h, 0, line, "\", \""),
            DARK.string,
            "{language}"
        );
    }
}

#[test]
fn the_code_of_a_page_takes_the_colors_of_its_language() {
    let lines = [
        "<div class=\"a\" onclick=\"go()\">",
        "<style>",
        "  .a { color: red; }",
        "</style>",
        "<script>",
        "  const x = 1;",
        "</script>",
    ];
    let mut h = Incremental::new("html", &DARK);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        lines.len(),
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 0, lines[0], "div"), DARK.tag);
    assert_eq!(color_at(&mut h, 0, lines[0], "class"), DARK.attribute);
    assert_eq!(color_at(&mut h, 0, lines[0], "\"a\""), DARK.string);
    // The handler is JavaScript: a call, not a string.
    assert_eq!(color_at(&mut h, 0, lines[0], "go"), DARK.function);
    assert_eq!(color_at(&mut h, 2, lines[2], "color"), DARK.key);
    assert_eq!(color_at(&mut h, 5, lines[5], "const"), DARK.keyword);
    assert_eq!(color_at(&mut h, 5, lines[5], "1"), DARK.number);
}

#[test]
fn the_blocks_of_pug_take_the_colors_of_their_language() {
    let lines = [
        "div.box(title='x')",
        "  script.",
        "    const y = 2;",
        "  //- note",
    ];
    let mut h = Incremental::new("pug", &DARK);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        lines.len(),
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 0, lines[0], "div"), DARK.tag);
    assert_eq!(color_at(&mut h, 0, lines[0], "'x'"), DARK.string);
    assert_eq!(color_at(&mut h, 2, lines[2], "const"), DARK.keyword);
    assert_eq!(color_at(&mut h, 3, lines[3], "//- note"), DARK.comment);
}

#[test]
fn toml_comes_from_its_plugin_syntax() {
    let lines = [
        "[package] # the crate",
        "name = \"x\"",
        "deps = { serde = 1.5, on = true }",
        "when = 1979-05-27",
    ];
    let mut h = Incremental::new("toml", &DARK);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        4,
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 0, lines[0], "package"), DARK.tag);
    assert_eq!(color_at(&mut h, 0, lines[0], "# the"), DARK.comment);
    assert_eq!(color_at(&mut h, 1, lines[1], "name"), DARK.key);
    assert_eq!(color_at(&mut h, 1, lines[1], "\"x\""), DARK.string);
    assert_eq!(color_at(&mut h, 2, lines[2], "serde"), DARK.key);
    assert_eq!(color_at(&mut h, 2, lines[2], "1.5"), DARK.number);
    assert_eq!(color_at(&mut h, 2, lines[2], "true"), DARK.keyword);
    assert_eq!(color_at(&mut h, 3, lines[3], "1979"), DARK.constant);
}

#[test]
fn dockerfile_comes_from_its_plugin_syntax() {
    let lines = [
        "# syntax=docker/dockerfile:1",
        "FROM node:22 AS build",
        "COPY --from=build /app \"$HOME/x\"",
        "RUN npm ci \\",
        "    && npm run build",
        "EXPOSE 8080",
    ];
    let mut h = Incremental::new("dockerfile", &DARK);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        6,
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 1, lines[1], "FROM"), DARK.keyword);
    assert_eq!(color_at(&mut h, 1, lines[1], "AS"), DARK.keyword);
    assert_eq!(color_at(&mut h, 2, lines[2], "--from"), DARK.attribute);
    assert_eq!(color_at(&mut h, 2, lines[2], "\"$HOME"), DARK.string);
    assert_eq!(color_at(&mut h, 3, lines[3], "RUN"), DARK.keyword);
    assert_eq!(color_at(&mut h, 5, lines[5], "EXPOSE"), DARK.keyword);
    assert_eq!(color_at(&mut h, 5, lines[5], "8080"), DARK.number);
}

#[test]
fn http_requests_come_from_their_plugin_syntax() {
    let lines = [
        "@host = localhost:8080",
        "### Users",
        "GET http://{{host}}/users HTTP/1.1",
        "Accept: application/json",
        "",
        "{\"name\": \"x\", \"n\": 1}",
    ];
    let mut h = Incremental::new("http", &DARK);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        lines.len(),
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 0, lines[0], "host"), DARK.key);
    assert_eq!(color_at(&mut h, 1, lines[1], "Users"), DARK.comment);
    assert_eq!(color_at(&mut h, 2, lines[2], "GET"), DARK.keyword);
    assert_eq!(color_at(&mut h, 2, lines[2], "http:"), DARK.function);
    assert_eq!(color_at(&mut h, 2, lines[2], "host"), DARK.constant);
    assert_eq!(color_at(&mut h, 2, lines[2], "HTTP/1.1"), DARK.number);
    assert_eq!(color_at(&mut h, 3, lines[3], "Accept"), DARK.key);
    assert_eq!(color_at(&mut h, 5, lines[5], "\"name\""), DARK.key);
    assert_eq!(color_at(&mut h, 5, lines[5], "\"x\""), DARK.string);
    assert_eq!(color_at(&mut h, 5, lines[5], "1"), DARK.number);
}

#[test]
fn cargo_lock_is_colored_as_toml() {
    let lines = ["[[package]]", "name = \"serde\""];
    let mut h = Incremental::new("cargo-lock", &DARK);
    assert!(h.advance(
        |i| lines.get(i).map(|l| l.to_string()),
        2,
        Duration::from_secs(5)
    ));
    assert_eq!(color_at(&mut h, 0, lines[0], "package"), DARK.tag);
    assert_eq!(color_at(&mut h, 1, lines[1], "name"), DARK.key);
}

#[test]
fn ndjson_is_colored_as_json_line_after_line() {
    let lines = [
        "{\"name\": \"a\", \"n\": 1, \"ok\": true}",
        "{\"name\": \"b\", \"n\": 2, \"ok\": null}",
    ];
    let mut h = Incremental::new("ndjson", &DARK);
    let mut json = Incremental::new("json", &DARK);
    for h in [&mut h, &mut json] {
        assert!(h.advance(
            |i| lines.get(i).map(|l| l.to_string()),
            2,
            Duration::from_secs(5)
        ));
    }
    assert_eq!(color_at(&mut h, 0, lines[0], "\"a\""), DARK.string);
    assert_eq!(color_at(&mut h, 0, lines[0], "1"), DARK.number);
    // The second value of the file is colored as the first one.
    assert_eq!(color_at(&mut h, 1, lines[1], "\"b\""), DARK.string);
    assert_eq!(color_at(&mut h, 1, lines[1], "2"), DARK.number);
    assert_eq!(
        color_at(&mut h, 1, lines[1], "\"name\""),
        color_at(&mut json, 0, lines[0], "\"name\"")
    );
    assert_eq!(
        color_at(&mut h, 1, lines[1], "null"),
        color_at(&mut json, 0, lines[0], "true")
    );
}
