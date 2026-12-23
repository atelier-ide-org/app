use super::*;
use crate::app::history::Version;
use std::fs;

#[test]
fn ago_counts_minutes_hours_and_days() {
    assert_eq!(ago(30_000, 0), tr!("just_now"));
    assert_eq!(ago(120_000, 0), trf!("min_ago", s = 2));
    assert_eq!(ago(2 * 3_600_000, 0), trf!("h_ago", s = 2));
    assert_eq!(ago(3 * 86_400_000, 0), trf!("days_ago", s = 3));
    // A time ahead of now is now.
    assert_eq!(ago(0, 5_000), tr!("just_now"));
}

#[test]
fn the_sides_of_a_change_are_the_version_before_it_or_the_file_now() {
    let dir = std::env::temp_dir().join(format!("atelier-local-history-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (before, version, file) = (dir.join("1.txt"), dir.join("2.txt"), dir.join("a.rs"));
    fs::write(&before, "one\n").unwrap();
    fs::write(&version, "two\n").unwrap();
    let mut change = Change {
        file: file.clone(),
        version: Version {
            path: version,
            at: 2,
            size: 4,
        },
        previous: Some(before),
        kind: Kind::Changed,
    };
    assert_eq!(sides(&change, false), ("one\n".into(), "two\n".into()));
    // The file is gone: nothing on the right.
    assert_eq!(sides(&change, true), ("two\n".into(), String::new()));
    fs::write(&file, "three\n").unwrap();
    assert_eq!(sides(&change, true), ("two\n".into(), "three\n".into()));
    // The first version kept: nothing before it.
    change.previous = None;
    assert_eq!(sides(&change, false), (String::new(), "two\n".into()));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_refactoring_puts_the_label_before_it() {
    let name = before_refactoring(" Change Signature… ");
    assert_eq!(
        name,
        trf!(
            "local_history.before_refactoring",
            name = "Change Signature"
        )
    );
    assert!(name.contains("Change Signature") && !name.contains('…'));
    let base =
        std::env::temp_dir().join(format!("atelier-refactoring-label-{}", std::process::id()));
    let root = Path::new("/project");
    history::put_label(&base, root, &name);
    let labels = history::labels(&base, root);
    let _ = fs::remove_dir_all(&base);
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].name, name);
}

#[test]
fn a_server_edit_has_its_own_label_when_it_changes_several_files_after_no_refactoring() {
    use std::time::Duration;
    assert!(server_edit_needs_label(2, None));
    assert!(!server_edit_needs_label(1, None), "one file: no label");
    assert!(
        !server_edit_needs_label(3, Some(Duration::from_secs(2))),
        "the move's label covers it"
    );
    assert!(server_edit_needs_label(3, Some(Duration::from_secs(60))));
}
