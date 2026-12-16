use super::*;

fn case(shown: &str, status: Status) -> Case {
    Case {
        shown: shown.split('/').map(str::to_string).collect(),
        file: None,
        path: Vec::new(),
        id: String::new(),
        status,
        seconds: Some(1.0),
        message: String::new(),
        line: None,
    }
}

fn shown(rows: &[Row]) -> Vec<(usize, &str, Status)> {
    rows.iter().map(|r| (r.depth, r.name(), r.status)).collect()
}

#[test]
fn a_case_told_twice_is_completed() {
    let mut results = Results::new("x".into());
    results.add(case("a/b", Status::Failed));
    let mut again = case("a/b", Status::Failed);
    again.message = "why".into();
    again.seconds = None;
    results.add(again);
    assert_eq!(results.cases.len(), 1);
    assert_eq!(results.cases[0].message, "why");
    assert_eq!(results.cases[0].seconds, Some(1.0));
}

#[test]
fn the_tree_has_the_groups() {
    let cases = vec![
        case("a/x/1", Status::Passed),
        case("b/2", Status::Skipped),
        case("a/x/3", Status::Failed),
    ];
    let rows_all = rows(&cases, &Filter::default());
    assert_eq!(
        shown(&rows_all),
        vec![
            (0, "a", Status::Failed),
            (1, "x", Status::Failed),
            (2, "1", Status::Passed),
            (2, "3", Status::Failed),
            (0, "b", Status::Skipped),
            (1, "2", Status::Skipped),
        ]
    );
    assert_eq!(rows_all[0].seconds, 2.0);
    let filter = Filter {
        hide_passed: true,
        hide_skipped: true,
        ..Filter::default()
    };
    assert_eq!(rows(&cases, &filter).len(), 3);
}

#[test]
fn every_group_closes_and_opens() {
    let cases = vec![
        case("a/x/1", Status::Passed),
        case("b/2", Status::Passed),
        case("a/x/3", Status::Failed),
    ];
    let mut filter = Filter::default();
    filter.toggled = toggled(&cases, &filter, false);
    assert_eq!(rows(&cases, &filter).len(), 2);
    filter.toggled = toggled(&cases, &filter, true);
    assert_eq!(rows(&cases, &filter).len(), 6);
}

#[test]
fn a_large_run_opens_its_failures_only() {
    let mut cases: Vec<Case> = (0..50)
        .map(|n| case(&format!("good/{n}"), Status::Passed))
        .collect();
    cases.push(case("bad/1", Status::Failed));
    let all = rows(&cases, &Filter::default());
    let names: Vec<&str> = all.iter().map(Row::name).collect();
    assert_eq!(names, ["good", "bad", "1"]);
}
