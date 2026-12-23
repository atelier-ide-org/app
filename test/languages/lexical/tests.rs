use super::*;
use crate::languages::{csharp, kotlin};

fn words(text: &str, spec: &Spec) -> Vec<String> {
    let lexed = lex(text, spec);
    lexed
        .tokens
        .iter()
        .filter(|t| t.kind == Kind::Word)
        .map(|t| word(text, t).to_string())
        .collect()
}

#[test]
fn comments_and_strings_hold_no_words() {
    let text = "val a = \"b ${c + \"d\"} e\" // f\n/* g /* h */ i */ val `j k` = 'l'";
    assert_eq!(
        words(text, &kotlin::analysis::SPEC),
        ["val", "a", "val", "j k"]
    );
    let text = "var a = @\"b \"\"c\"\" d\"; var e = $\"{f[\"g\"]} h\"; // i\n#if DEBUG j\nvar @class = \"\"\"k \" l\"\"\";";
    assert_eq!(
        words(text, &csharp::analysis::SPEC),
        ["var", "a", "var", "e", "var", "class"]
    );
}

#[test]
fn brackets_left_open_are_errors() {
    let spec = &kotlin::analysis::SPEC;
    assert!(syntax_errors("fun a() { b(\"}\") }", spec).is_empty());
    let errors = syntax_errors("fun a() {\n  b(1]\n", spec);
    let messages: Vec<&str> = errors.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert_eq!(errors[0].range, 8..9);
    let errors = syntax_errors("val s = \"open\nval t = 1 /* never", spec);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert_eq!(errors[0].message, tr!("lexical.unclosed_string"));
    assert_eq!(errors[1].message, tr!("lexical.unclosed_comment"));
}

#[test]
fn the_name_under_the_caret_is_found_everywhere_but_in_strings() {
    let text = "val count = 1\nfun f() = count + \"count\".length + count";
    let spec = &kotlin::analysis::SPEC;
    let found = highlights(text, 6, spec);
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|r| &text[r.clone()] == "count"));
    // A keyword is no name.
    assert!(highlights(text, 1, spec).is_empty());
}

#[test]
fn completion_offers_the_names_and_keywords_but_not_members() {
    let spec = &kotlin::analysis::SPEC;
    let text = "val total = 1\nval x = to";
    let decls = kotlin::analysis::declarations(text);
    let found = complete(text, text.len(), false, spec, &decls).expect("completion");
    assert_eq!(found.from, text.len() - 2);
    let labels: Vec<&str> = found.items.iter().map(|i| i.label.as_str()).collect();
    assert!(
        labels.contains(&"total") && labels.contains(&"val"),
        "{labels:?}"
    );
    // The word typed is not offered.
    assert!(!labels.contains(&"to"));
    assert!(complete("a.to", 4, false, spec, &decls).is_none());
    assert!(complete("// to", 5, true, spec, &decls).is_none());
    assert!(complete("val x = ", 8, false, spec, &decls).is_none());
}
