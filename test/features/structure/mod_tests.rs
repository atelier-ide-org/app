use super::*;
use crate::languages::ItemKind;

fn symbol(name: &str, depth: usize, at: usize) -> Symbol {
    Symbol {
        name: name.into(),
        kind: ItemKind::Function,
        detail: String::new(),
        range: at..at + name.len(),
        depth,
    }
}

/// `Counter { new, add }`, `Point { x }`, `main`.
fn symbols() -> Vec<Symbol> {
    vec![
        symbol("Counter", 0, 0),
        symbol("new", 1, 20),
        symbol("add", 1, 60),
        symbol("Point", 0, 100),
        symbol("x", 1, 120),
        symbol("main", 0, 200),
    ]
}

fn names(symbols: &[Symbol], rows: &[usize]) -> Vec<String> {
    rows.iter()
        .map(|&i| format!("{}{}", "  ".repeat(symbols[i].depth), symbols[i].name))
        .collect()
}

#[test]
fn the_tree_follows_the_depth_of_the_symbols() {
    let s = symbols();
    assert_eq!(parent(&s, 2), Some(0));
    assert_eq!(parent(&s, 3), None);
    assert_eq!(parent(&s, 4), Some(3));
    assert!(has_children(&s, 0));
    assert!(!has_children(&s, 1));
    assert!(!has_children(&s, 5));
    assert_eq!(key(&s, 2), "Counter/add");
    assert_eq!(key(&s, 5), "main");
}

#[test]
fn a_collapsed_symbol_hides_what_it_holds() {
    let s = symbols();
    let all = rows(&s, &HashSet::new(), "");
    assert_eq!(all, (0..6).collect::<Vec<_>>());
    let collapsed = HashSet::from(["Counter".to_string()]);
    assert_eq!(
        names(&s, &rows(&s, &collapsed, "")),
        ["Counter", "Point", "  x", "main"]
    );
}

#[test]
fn the_filter_keeps_the_matches_and_what_holds_them() {
    let s = symbols();
    let collapsed = HashSet::from(["Counter".to_string()]);
    assert_eq!(
        names(&s, &rows(&s, &collapsed, "ad")),
        ["Counter", "  add"],
        "a collapsed symbol shows the matches it holds"
    );
    assert_eq!(names(&s, &rows(&s, &collapsed, " MAIN ")), ["main"]);
    assert!(rows(&s, &collapsed, "zzz").is_empty());
}

#[test]
fn the_caret_is_in_the_last_symbol_that_starts_before_it() {
    let s = symbols();
    assert_eq!(current(&s, 70), Some(2));
    assert_eq!(current(&s, 100), Some(3));
    assert_eq!(current(&s, 500), Some(5));
    assert_eq!(current(&[symbol("late", 0, 10)], 5), None);
}
