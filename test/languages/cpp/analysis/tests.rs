use super::*;

const SAMPLE: &str = "\
#include <stdio.h>
#define MAX 10

namespace geo {

struct Point {
    int x;
    int y;
};

enum Color { RED, GREEN = 2 };

class Shape {
public:
    virtual double area() const;
private:
    int sides;
};

double Shape::area() const {
    double total = 0;
    for (int i = 0; i < sides; i++) {
        total += i;
    }
    return total;
}

}

typedef unsigned long size;

int main(int argc, char *argv[]) {
    int count = argc;
    printf(\"%d\", count);
    return 0;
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
    assert!(
        syntax_errors(SAMPLE).is_empty(),
        "{:?}",
        syntax_errors(SAMPLE)
    );
}

#[test]
fn c_code_that_is_not_cpp_has_no_error() {
    let c = "int main(void) {\n    int new = 1;\n    int class = new;\n    return class;\n}\n";
    assert!(syntax_errors(c).is_empty());
    assert!(!syntax_errors("int main( {\n").is_empty());
}

#[test]
fn structure_has_types_members_and_functions() {
    let found = names(&symbols(SAMPLE));
    let expected: Vec<(String, usize)> = [
        ("MAX", 0),
        ("geo", 0),
        ("Point", 1),
        ("x", 2),
        ("y", 2),
        ("Color", 1),
        ("RED", 2),
        ("GREEN", 2),
        ("Shape", 1),
        ("area", 2),
        ("sides", 2),
        ("Shape::area", 1),
        ("size", 0),
        ("main", 0),
    ]
    .iter()
    .map(|(n, d)| (n.to_string(), *d))
    .collect();
    assert_eq!(found, expected);
    let main = symbols(SAMPLE)
        .into_iter()
        .find(|s| s.name == "main")
        .unwrap();
    assert_eq!(main.kind, ItemKind::Function);
    assert_eq!(main.detail, "(int argc, char *argv[]): int");
}

#[test]
fn goes_to_a_local_then_to_a_file_name() {
    let use_count = SAMPLE.find("count);").unwrap();
    let found = definition(SAMPLE, use_count);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].line, found[0].column),
        at(SAMPLE.find("count = argc").unwrap())
    );

    let use_argc = SAMPLE.find("= argc").unwrap() + 2;
    let found = definition(SAMPLE, use_argc);
    assert_eq!(
        (found[0].line, found[0].column),
        at(SAMPLE.find("argc,").unwrap())
    );
}

#[test]
fn highlights_every_use_of_a_name() {
    let at = SAMPLE.find("total = 0").unwrap();
    assert_eq!(highlights(SAMPLE, at).len(), 3);
}

#[test]
fn completes_names_keywords_and_snippets() {
    let src = "int helper(void) { return 1; }\nint main(void) {\n    he\n}\n";
    let at = src.find("    he\n").unwrap() + 6;
    let found = complete(src, at, false).unwrap();
    let labels: Vec<&str> = found.items.iter().map(|i| i.label.as_str()).collect();
    assert!(labels.contains(&"helper"));
    assert!(labels.contains(&"return"));
    assert!(labels.contains(&"inc"));
    let member = "struct P { int x; };\nint f(struct P *p) { return p->";
    assert!(complete(member, member.len(), true).is_none());
}
