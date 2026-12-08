use super::*;

#[test]
fn finds_the_code_gh_gives() {
    assert_eq!(
        one_time_code("! First copy your one-time code: 1A2B-3C4D"),
        Some("1A2B-3C4D".to_string())
    );
    assert_eq!(
        one_time_code("Open this URL to continue in your web browser"),
        None
    );
    assert_eq!(one_time_code("a self-made word"), None);
}

#[test]
fn reads_the_repositories_of_the_account() {
    let found = read_repositories(
        r#"[{"full_name": "o/app", "clone_url": "https://github.com/o/app.git",
             "private": true, "description": null},
            {"full_name": "o/site", "clone_url": "https://github.com/o/site.git",
             "private": false, "description": "The site"},
            {"full_name": "o/broken"}]"#,
    );
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].name, "o/app");
    assert!(found[0].private);
    assert_eq!(found[0].description, "");
    assert_eq!(found[1].url, "https://github.com/o/site.git");
    assert_eq!(found[1].description, "The site");
}

#[test]
fn reads_no_repository_in_what_is_not_a_list() {
    assert!(read_repositories("not json").is_empty());
    assert!(read_repositories(r#"{"message": "Bad credentials"}"#).is_empty());
}
