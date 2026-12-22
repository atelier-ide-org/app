use super::*;

fn file(lines: &[(usize, u64)], branches: &[(usize, bool)]) -> FileCov {
    FileCov {
        lines: lines.iter().copied().collect(),
        branches: branches.to_vec(),
    }
}

fn report(root: &Path) -> Report {
    let mut files = BTreeMap::new();
    files.insert(root.join("src/a/one.rs"), file(&[(1, 1), (2, 0)], &[]));
    files.insert(
        root.join("src/a/two.rs"),
        file(&[(1, 1), (2, 1)], &[(2, true), (2, false)]),
    );
    files.insert(root.join("src/b/c/three.rs"), file(&[(1, 0)], &[]));
    files.insert(root.join("main.rs"), file(&[(1, 3)], &[]));
    Report {
        title: "tests".into(),
        files,
    }
}

#[test]
fn the_stats_of_a_file_count_its_lines_and_branches_that_ran() {
    let stats = Stats::of(&file(&[(1, 1), (2, 0), (3, 4)], &[(3, true), (3, false)]));
    assert_eq!(
        stats,
        Stats {
            lines: 3,
            covered: 2,
            branches: 2,
            taken: 1
        }
    );
    assert_eq!(shown(stats.line_percent()), "66%");
    assert_eq!(shown(stats.branch_percent()), "50%");
    assert_eq!(shown(Stats::default().line_percent()), "–");
}

#[test]
fn the_gutter_marks_say_covered_partly_or_not_by_0_based_line() {
    let marks = marks(&file(&[(1, 2), (2, 0), (3, 1)], &[(3, true), (3, false)]));
    let states: Vec<(usize, CoverState)> = marks.iter().map(|m| (m.line, m.state)).collect();
    assert_eq!(
        states,
        [
            (0, CoverState::Covered),
            (1, CoverState::Uncovered),
            (2, CoverState::Partial)
        ]
    );
    assert_eq!(marks[0].hits, 2);
}

#[test]
fn the_tree_sums_folders_and_joins_a_folder_with_its_only_folder() {
    let root = PathBuf::from("/p");
    let report = report(&root);
    let rows = rows(&report, &root, &HashSet::new(), Sort::Name);
    let shown: Vec<String> = rows
        .iter()
        .map(|r| {
            format!(
                "{}{} {}/{}",
                "  ".repeat(r.depth),
                r.name,
                r.stats.covered,
                r.stats.lines
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            "src 3/5",
            "  a 3/4",
            "    one.rs 1/2",
            "    two.rs 2/2",
            "  b/c 0/1",
            "    three.rs 0/1",
            "main.rs 1/1",
        ]
    );
    assert_eq!(report.total().lines, 6);
    assert_eq!(rows[4].path, root.join("src").join("b").join("c"));
}

#[test]
fn a_collapsed_folder_hides_its_content_and_the_least_covered_can_come_first() {
    let root = PathBuf::from("/p");
    let report = report(&root);
    let collapsed: HashSet<PathBuf> = [root.join("src").join("a")].into();
    let names: Vec<String> = rows(&report, &root, &collapsed, Sort::Coverage)
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(names, ["src", "b/c", "three.rs", "a", "main.rs"]);
}

#[test]
fn a_file_of_the_editor_is_found_whatever_its_form() {
    let root = PathBuf::from("/p");
    let report = report(&root);
    assert!(report.find(&root.join("main.rs")).is_some());
    assert!(report.find(&root.join("other.rs")).is_none());
}

#[test]
fn the_project_tree_labels_files_and_folders_with_their_share_of_lines_that_ran() {
    let root = PathBuf::from("/p");
    let labels = Labels::new(&report(&root));
    // one.rs: 1 of 2; two.rs: 2 of 2; three.rs: 0 of 1; main.rs: 1 of 1.
    let one = labels.get(&root.join("src/a/one.rs")).expect("a file");
    assert_eq!(one, ("50%".into(), CoverState::Partial.color()));
    let a = labels.get(&root.join("src/a")).expect("a folder");
    assert_eq!(a, ("75%".into(), CoverState::Partial.color()));
    let c = labels.get(&root.join("src/b/c")).expect("a folder");
    assert_eq!(c, ("0%".into(), CoverState::Uncovered.color()));
    assert_eq!(labels.get(&root).expect("the root").0, "66%");
    assert_eq!(
        labels.get(&root.join("main.rs")),
        Some(("100%".into(), CoverState::Covered.color()))
    );
    assert_eq!(labels.get(&root.join("README.md")), None);
    assert_eq!(labels.get(&root.join("src/b/other")), None);
}

#[cfg(windows)]
#[test]
fn a_label_is_found_whatever_the_case_and_the_slashes_on_windows() {
    let root = PathBuf::from(r"C:\p");
    let labels = Labels::new(&report(&root));
    assert!(labels.get(Path::new("c:/P/SRC/a/one.rs")).is_some());
}
