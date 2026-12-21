use super::*;

fn scope(name: &str, reference: i64, expensive: bool) -> Scope {
    Scope {
        name: name.into(),
        reference,
        expensive,
    }
}

fn variable(name: &str, value: &str, reference: i64) -> Variable {
    Variable {
        name: name.into(),
        value: value.into(),
        kind: Some("i32".into()),
        reference,
        expression: None,
    }
}

/// The variables of a program: locals (1) with a struct (10), which holds a list (11) that
/// the adapter has not given yet; registers (2) and globals (3).
fn program(reference: i64) -> Option<Vec<Variable>> {
    match reference {
        1 => Some(vec![
            variable("count", "3", 0),
            variable("point", "Point", 10),
        ]),
        10 => Some(vec![variable("x", "1", 0), variable("items", "Vec(2)", 11)]),
        3 => Some(vec![variable("LIMIT", "10", 0)]),
        _ => None,
    }
}

fn shape(rows: &[Row]) -> Vec<(usize, &str, Option<bool>)> {
    rows.iter()
        .map(|r| (r.depth, r.name.as_str(), r.open))
        .collect()
}

fn key(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

#[test]
fn the_first_cheap_scope_is_open() {
    let scopes = [
        scope("Registers", 2, true),
        scope("Locals", 1, false),
        scope("Globals", 3, false),
    ];
    let mut asked = Vec::new();
    let made = rows(&scopes, &HashSet::new(), &mut |reference| {
        asked.push(reference);
        program(reference)
    });
    assert_eq!(
        shape(&made),
        [
            (0, "Registers", Some(false)),
            (0, "Locals", Some(true)),
            (1, "count", None),
            (1, "point", Some(false)),
            (0, "Globals", Some(false)),
        ]
    );
    // What is closed is not asked.
    assert_eq!(asked, [1]);
    assert_eq!(made[2].key, key(&["Locals", "count"]));
    assert_eq!(made[2].value, "3");
    assert_eq!(made[2].of.as_deref(), Some("i32"));
}

#[test]
fn an_open_node_shows_its_children_or_waits_for_them() {
    let scopes = [scope("Locals", 1, false), scope("Globals", 3, false)];
    let mut toggled = HashSet::new();
    toggled.insert(key(&["Locals", "point"]));
    toggled.insert(key(&["Locals", "point", "items"]));
    toggled.insert(key(&["Globals"]));
    let made = rows(&scopes, &toggled, &mut program);
    assert_eq!(
        shape(&made),
        [
            (0, "Locals", Some(true)),
            (1, "count", None),
            (1, "point", Some(true)),
            (2, "x", None),
            (2, "items", Some(true)),
            (3, "", None),
            (0, "Globals", Some(true)),
            (1, "LIMIT", None),
        ]
    );
    assert_eq!(made[5].kind, Kind::Loading);
    assert!(made.iter().filter(|r| r.kind == Kind::Loading).count() == 1);

    // The scope that is open by default closes when it is toggled.
    let mut toggled = HashSet::new();
    toggled.insert(key(&["Locals"]));
    let made = rows(&scopes, &toggled, &mut program);
    assert_eq!(
        shape(&made),
        [(0, "Locals", Some(false)), (0, "Globals", Some(false))]
    );
}

fn piece(stream: Stream, text: &str) -> Output {
    Output {
        stream,
        text: text.into(),
    }
}

fn texts(console: &Console) -> Vec<(Stream, &str)> {
    (console.lines.iter())
        .map(|l| (l.stream, l.text.as_str()))
        .collect()
}

#[test]
fn the_output_is_cut_in_lines() {
    use Stream::{Console as Debugger, Stderr, Stdout};
    let mut output = vec![
        piece(Stdout, "one\ntw"),
        piece(Stdout, "o\r\n\nthree"),
        piece(Stderr, "oops\n"),
        piece(Stdout, "\x1b[32mgreen\x1b[0m\n"),
    ];
    let mut console = Console::default();
    console.feed(&output);
    assert_eq!(
        texts(&console),
        [
            (Stdout, "one"),
            (Stdout, "two"),
            (Stdout, ""),
            (Stdout, "three"),
            (Stderr, "oops"),
            (Stdout, "green"),
        ]
    );
    // Only what is new is read.
    console.feed(&output);
    assert_eq!(console.lines.len(), 6);
    output.push(piece(Debugger, "x = "));
    console.feed(&output);
    output.push(piece(Debugger, "3\n"));
    console.feed(&output);
    assert_eq!(console.lines.last().unwrap().text, "x = 3");
    assert_eq!(console.lines.len(), 7);

    // What was cleared does not come back; what is written next is shown.
    console.clear();
    console.feed(&output);
    assert!(console.lines.is_empty());
    output.push(piece(Stdout, "after\n"));
    console.feed(&output);
    assert_eq!(texts(&console), [(Stdout, "after")]);

    // Another session starts its output again.
    console.feed(&[piece(Stdout, "new\n")]);
    assert_eq!(texts(&console), [(Stdout, "new")]);
}

#[test]
fn a_very_long_line_goes_on_the_next_one() {
    let mut console = Console::default();
    // A character of two bytes sits where the line is cut.
    let long = format!("a{}", "é".repeat(MAX_LINE));
    console.feed(&[piece(Stream::Stdout, &long), piece(Stream::Stdout, "end\n")]);
    assert!(console.lines.len() >= 2);
    assert!(console.lines.iter().all(|l| l.text.len() <= MAX_LINE));
    let whole: String = console.lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(whole, format!("{long}end"));
}

#[test]
fn the_status_says_where_the_program_is() {
    let stop = Stop {
        reason: "exception".into(),
        description: Some("division by zero\n".into()),
        thread: Some(1),
    };
    let (text, bad) = status(&State::Stopped, Some(&stop), None, None);
    assert!(text.ends_with("division by zero"), "{text}");
    assert!(!bad);
    let (text, _) = status(&State::Starting("Building…".into()), None, None, None);
    assert_eq!(text, "Building…");
    let (text, bad) = status(&State::Ended, None, None, Some(101));
    assert!(text.contains("101") && bad, "{text}");
    assert!(!status(&State::Ended, None, None, Some(0)).1);
    assert!(!status(&State::Ended, None, Some(""), None).1);
    let (text, bad) = status(&State::Ended, None, Some("no adapter"), Some(0));
    assert_eq!((text.as_str(), bad), ("no adapter", true));
}

#[test]
fn the_input_line_remembers_its_expressions() {
    let mut view = View::default();
    assert_eq!(view.entered(), None);
    for expression in ["a + 1", "  b  ", "a + 1"] {
        view.input = expression.into();
        assert_eq!(view.entered().as_deref(), Some(expression.trim()));
    }
    assert_eq!(view.history, ["b", "a + 1"]);
    view.recall(true);
    assert_eq!(view.input, "a + 1");
    view.recall(true);
    view.recall(true);
    assert_eq!(view.input, "b");
    view.recall(false);
    assert_eq!(view.input, "a + 1");
    view.recall(false);
    assert_eq!(view.input, "");
}

#[test]
fn a_missing_icon_has_a_stand_in() {
    assert_eq!(icon("run", "stop"), "run");
    assert_eq!(icon("no such icon", "stop"), "stop");
}
