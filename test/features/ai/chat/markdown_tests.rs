use super::*;

fn code(language: &str, code: &str, closed: bool) -> Segment {
    Segment::Code {
        language: language.into(),
        code: code.into(),
        closed,
    }
}

/// The fenced blocks come out with the first word of their info string, the text around them
/// as it is.
#[test]
fn code_blocks_come_out_with_their_language() {
    let md = "Here:\n\n```rust title=x\nfn main() {}\n```\n\nThen ~~~\n~~~py\nprint(1)\n\n~~~\nend";
    assert_eq!(
        segments(md),
        vec![
            Segment::Text("Here:\n\n".into()),
            code("rust", "fn main() {}", true),
            Segment::Text("\nThen ~~~\n".into()),
            code("py", "print(1)\n", true),
            Segment::Text("end".into()),
        ]
    );
    assert_eq!(
        code_blocks(md),
        vec![
            ("rust".to_string(), "fn main() {}".to_string()),
            ("py".to_string(), "print(1)\n".to_string()),
        ]
    );
}

/// While the answer streams, the block not closed yet is code all the same.
#[test]
fn a_block_still_coming_is_open() {
    assert_eq!(
        segments("Text\n```js\nlet a = 1;\nlet b"),
        vec![
            Segment::Text("Text\n".into()),
            code("js", "let a = 1;\nlet b", false)
        ]
    );
}

/// A longer fence holds shorter ones; backticks in the info string make inline code, not a
/// block; text of white space only is left out; Windows line ends are taken off the code.
#[test]
fn fences_close_as_commonmark_says() {
    assert_eq!(
        segments("````md\n```rust\nx\n```\n````"),
        vec![code("md", "```rust\nx\n```", true)]
    );
    assert_eq!(
        segments("```a``` b"),
        vec![Segment::Text("```a``` b".into())]
    );
    assert_eq!(segments("```\nx\n```\n\n"), vec![code("", "x", true)]);
    assert_eq!(
        segments("```rust\r\nfn a() {}\r\n```\r\n"),
        vec![code("rust", "fn a() {}", true)]
    );
    assert_eq!(segments(""), vec![]);
}

#[test]
fn new_files_are_named_after_the_language() {
    assert_eq!(suggested_name("Rust"), "new_file.rs");
    assert_eq!(suggested_name("c++"), "new_file.cpp");
    assert_eq!(suggested_name("typescript"), "new_file.ts");
    assert_eq!(suggested_name("dockerfile"), "Dockerfile");
    assert_eq!(suggested_name(""), "new_file.txt");
}
