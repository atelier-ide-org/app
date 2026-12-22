use super::*;

const SAMPLE: &str = "\
package store

import \"fmt\"

const Limit = 3

var cache, hits int

type Item struct {
\tName  string
\tPrice float64
}

type Shelf interface {
\tAdd(item Item) error
}

func (s *Store) Add(item Item) error {
\ttotal := item.Price
\tfor _, other := range s.items {
\t\ttotal += other.Price
\t}
\tfmt.Println(total)
\treturn nil
}

type Store struct {
\titems []Item
}

func New(limit int) *Store {
\treturn &Store{}
}
";

/// The line and column of an offset of the sample.
fn at(offset: usize) -> (usize, usize) {
    crate::languages::lsp::to_position(SAMPLE, offset)
}

fn names(symbols: &[Symbol]) -> Vec<(String, usize)> {
    symbols.iter().map(|s| (s.name.clone(), s.depth)).collect()
}

#[test]
fn reads_without_errors() {
    assert!(syntax_errors(SAMPLE).is_empty());
}

#[test]
fn finds_a_syntax_error() {
    let errors = syntax_errors("package a\n\nfunc main() {\n\tx := \n}\n");
    assert!(!errors.is_empty());
}

#[test]
fn structure_has_types_with_their_members_and_methods() {
    let found = names(&symbols(SAMPLE));
    let expected: Vec<(String, usize)> = [
        ("Limit", 0),
        ("cache", 0),
        ("hits", 0),
        ("Item", 0),
        ("Name", 1),
        ("Price", 1),
        ("Shelf", 0),
        ("Add", 1),
        ("Store", 0),
        ("items", 1),
        ("Add", 1),
        ("New", 0),
    ]
    .iter()
    .map(|(n, d)| (n.to_string(), *d))
    .collect();
    assert_eq!(found, expected);
    let new = symbols(SAMPLE)
        .into_iter()
        .find(|s| s.name == "New")
        .unwrap();
    assert_eq!(new.kind, ItemKind::Function);
    assert_eq!(new.detail, "(limit int) *Store");
}

#[test]
fn a_method_of_a_type_of_another_file_stays_at_the_top() {
    let found = symbols("package a\n\nfunc (t T) Run() {}\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].depth, 0);
    assert_eq!(found[0].detail, "(T) ()");
}

#[test]
fn goes_to_a_local_then_to_a_package_name() {
    let use_total = SAMPLE.find("Println(total)").unwrap() + "Println(".len();
    let found = definition(SAMPLE, use_total);
    assert_eq!(found.len(), 1);
    let declared = SAMPLE.find("total :=").unwrap();
    assert_eq!((found[0].line, found[0].column), at(declared));

    let use_item = SAMPLE.find("item Item) error {").unwrap() + "item ".len();
    let found = definition(SAMPLE, use_item);
    assert_eq!(
        (found[0].line, found[0].column),
        at(SAMPLE.find("Item struct").unwrap())
    );
}

#[test]
fn highlights_every_use_of_a_name() {
    let at = SAMPLE.find("total :=").unwrap();
    assert_eq!(highlights(SAMPLE, at).len(), 3);
}

#[test]
fn completes_names_keywords_and_snippets() {
    let src = "package a\n\nfunc helper() {}\n\nfunc main() {\n\the\n}\n";
    let at = src.find("\the\n").unwrap() + 3;
    let found = complete(src, at, false).unwrap();
    let labels: Vec<&str> = found.items.iter().map(|i| i.label.as_str()).collect();
    assert!(labels.contains(&"helper"));
    assert!(labels.contains(&"func"));
    assert!(labels.contains(&"iferr"));
    assert!(labels.contains(&"append"));
    // After a dot, only the server knows.
    assert!(complete("package a\nvar x = fmt.Pr", 25, true).is_none());
}
