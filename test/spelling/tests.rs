use super::*;

fn checker() -> Checker {
    Checker::new(
        &[
            (
                include_str!("../../assets/dictionaries/en_US.aff"),
                include_str!("../../assets/dictionaries/en_US.dic"),
            ),
            (
                include_str!("../../assets/dictionaries/fr_FR.aff"),
                include_str!("../../assets/dictionaries/fr_FR.dic"),
            ),
        ],
        None,
    )
}

#[test]
fn both_languages_are_known() {
    let c = checker();
    assert!(c.is_correct("function"));
    assert!(c.is_correct("bonjour"));
    assert!(c.is_correct("éditeur"));
    assert!(!c.is_correct("fonctoin"));
    assert!(c.suggestions("fonctoin").iter().any(|s| s == "fonction"));
}

#[test]
fn comments_and_strings_are_prose_the_code_is_not() {
    let text = "fn main() {\n    // a commnet here\n    let s = \"a strng\"; // other\n}\n";
    let ranges = prose(text, "rs");
    let pieces: Vec<&str> = ranges.iter().map(|r| &text[r.clone()]).collect();
    assert_eq!(pieces, [" a commnet here", "a strng", " other"]);
}

#[test]
fn only_real_typos_are_reported() {
    let c = checker();
    let text = "// The quikc fox, camelCase, snake_case, UPPER, path/to/file.rs, 3rd, i18n and don't\nlet x = 1;\n";
    let found: Vec<&str> = typos(&c, text, "rs")
        .iter()
        .map(|r| &text[r.clone()])
        .collect();
    assert_eq!(found, ["quikc"]);
}

#[test]
fn markdown_skips_fenced_code() {
    let c = checker();
    let text = "Un textee ici.\n\n```rust\nlet fooo = 1;\n```\n\nFin du paragrahpe.\n";
    let found: Vec<&str> = typos(&c, text, "md")
        .iter()
        .map(|r| &text[r.clone()])
        .collect();
    assert_eq!(found, ["textee", "paragrahpe"]);
}

#[test]
fn added_words_are_right() {
    let dir = std::env::temp_dir().join(format!("atelier-spell-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let file = dir.join("dictionary.txt");
    let c = Checker::new(&[], Some(file.clone()));
    assert!(!c.is_correct("Atelierz"));
    c.add("Atelierz");
    assert!(c.is_correct("atelierz"));
    // Read again by another checker.
    assert!(Checker::new(&[], Some(file)).is_correct("ATELIERZ"));
    let _ = fs::remove_dir_all(dir);
}

fn words_of(name: &str) -> Vec<&str> {
    split_identifier(name)
        .into_iter()
        .map(|r| &name[r])
        .collect()
}

#[test]
fn names_are_split_into_words() {
    assert_eq!(words_of("parseHTTPResponse"), ["parse", "HTTP", "Response"]);
    assert_eq!(words_of("XMLHttpRequest"), ["XML", "Http", "Request"]);
    assert_eq!(words_of("MAX_BUFFER_SIZE"), ["MAX", "BUFFER", "SIZE"]);
    assert_eq!(words_of("snake_case_name"), ["snake", "case", "name"]);
    assert_eq!(words_of("__init__"), ["init"]);
    assert_eq!(words_of("utf8Decoder2go"), ["utf", "Decoder", "go"]);
    assert_eq!(words_of("x"), ["x"]);
}

fn declared(text: &str, language: &str) -> Vec<String> {
    declared_names(text, language)
        .into_iter()
        .map(|r| text[r].to_string())
        .collect()
}

#[test]
fn only_declared_names_outside_prose_are_read() {
    let text = "use std::fmt;\nfn parse_input(x: u8) {\n    let mut total = 0;\n    // let commented = 1;\n    let s = \"fn quoted\";\n    other::call(total);\n}\nstruct MyThing;\n";
    assert_eq!(
        declared(text, "rs"),
        ["parse_input", "total", "s", "MyThing"]
    );
    let text = "import { useState } from 'react';\nexport async function loadData() {}\nconst [a, b] = x;\nclass Widget extends Base {}\n";
    assert_eq!(declared(text, "ts"), ["loadData", "Widget"]);
    assert_eq!(
        declared("def run_job(self):\n    pass\n", "py"),
        ["run_job"]
    );
    assert!(declared("let x = 1", "md").is_empty());
}

#[test]
fn misspelled_words_of_declared_names() {
    let c = checker();
    let text = "fn recieve_data() {}\nlet parseHTTPRequst = 1;\nconst MAX_BUFER: usize = 3;\nlet ctx_cfg_idx = 2;\nstruct JsonReader;\nother_libary_call();\n";
    let found: Vec<&str> = name_typos(&c, text, "rs")
        .iter()
        .map(|r| &text[r.clone()])
        .collect();
    assert_eq!(found, ["recieve", "Requst", "BUFER"]);
}

#[test]
fn a_name_is_renamed_with_a_word_in_its_case() {
    assert_eq!(
        renamed("recieveData", 0..7, "receive").as_deref(),
        Some("receiveData")
    );
    assert_eq!(
        renamed("parseRequst", 5..11, "request").as_deref(),
        Some("parseRequest")
    );
    assert_eq!(
        renamed("MAX_BUFER", 4..9, "buffer").as_deref(),
        Some("MAX_BUFFER")
    );
    assert_eq!(renamed("a_bc", 2..4, "b c"), None);
    let text = "let parseRequst = 1;";
    assert_eq!(identifier_around(text, 9..15), 4..15);
}
