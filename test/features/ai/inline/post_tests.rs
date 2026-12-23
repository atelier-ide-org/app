use super::*;

fn cleaned(raw: &str, line_before: &str, suffix: &str) -> Option<String> {
    clean(raw, line_before, suffix)
}

#[test]
fn markdown_fences_and_chatter_go() {
    assert_eq!(
        cleaned("```rust\nlet x = 1;\n```", "", "").as_deref(),
        Some("let x = 1;")
    );
    assert_eq!(
        cleaned(
            "Here is the completion:\n```python\nreturn a + b\n```\nHope it helps!",
            "    ",
            ""
        )
        .as_deref(),
        Some("return a + b")
    );
    assert_eq!(
        cleaned("Sure! Here it is.\nfoo()", "", "").as_deref(),
        Some("foo()")
    );
    assert_eq!(
        cleaned("x = 1\r\ny = 2", "", "").as_deref(),
        Some("x = 1\ny = 2")
    );
}

#[test]
fn the_line_written_again_by_the_model_goes() {
    for raw in ["    let total = price * qty;", "let total = price * qty;"] {
        assert_eq!(
            cleaned(raw, "    let total = ", "").as_deref(),
            Some("price * qty;"),
            "{raw}"
        );
    }
    // The indentation of a blank line, written again.
    assert_eq!(cleaned("    go()", "    ", "").as_deref(), Some("go()"));
    // A line of one letter tells nothing: `a` then `a_value` is no echo.
    assert_eq!(cleaned("a_value", "a", "").as_deref(), Some("a_value"));
}

#[test]
fn what_repeats_the_text_after_the_caret_goes() {
    assert_eq!(
        cleaned("\"hello\")", "    print(", ")\n").as_deref(),
        Some("\"hello\"")
    );
    assert_eq!(
        cleaned("\n    run();\n}", "fn main() {", "\n}\n").as_deref(),
        Some("\n    run();")
    );
    // Nothing in common: nothing goes.
    assert_eq!(
        cleaned("x + 1", "    let y = ", ";\n").as_deref(),
        Some("x + 1")
    );
}

#[test]
fn ten_lines_at_most_without_trailing_blanks() {
    let raw: Vec<String> = (0..15).map(|i| format!("line{i}   ")).collect();
    let raw = raw.join("\n") + "\n\n";
    let suggestion = cleaned(&raw, "", "").unwrap();
    assert_eq!(suggestion.lines().count(), MAX_LINES);
    assert!(!suggestion.contains(' '));
    assert!(suggestion.starts_with("line0\nline1\n"));
    assert!(suggestion.ends_with("line9"));
}

#[test]
fn lines_after_the_first_are_indented_under_the_caret_line() {
    assert_eq!(
        cleaned("\n    go();\n}", "    if ready {", "").as_deref(),
        Some("\n        go();\n    }")
    );
    // Indented already: as it is.
    assert_eq!(
        cleaned("\n        go();\n    }", "    if ready {", "").as_deref(),
        Some("\n        go();\n    }")
    );
}

#[test]
fn nothing_left_is_no_suggestion() {
    assert_eq!(cleaned("   \n  ", "", ""), None);
    assert_eq!(cleaned("```\n```", "", ""), None);
    assert_eq!(cleaned("", "x", ""), None);
    // All of it was the closing bracket already there.
    assert_eq!(cleaned(")", "f(", ")"), None);
}

#[test]
fn typing_the_start_of_a_suggestion_keeps_the_rest() {
    assert_eq!(remaining("hello", ""), Some("hello"));
    assert_eq!(remaining("hello", "he"), Some("llo"));
    assert_eq!(remaining("hello", "hello"), None);
    assert_eq!(remaining("hello", "hx"), None);
}

#[test]
fn accept_word_takes_the_next_word() {
    assert_eq!(word_len("foo bar"), 3);
    assert_eq!(word_len(" bar"), 4);
    assert_eq!(word_len("\n    x = 1"), 6);
    assert_eq!(word_len(".method()"), 1);
    assert_eq!(word_len("();"), 3);
    assert_eq!(word_len(""), 0);
    assert_eq!(word_len("é_t + 1"), 4);
}
