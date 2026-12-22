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
