use super::*;

fn args(call: &Call) -> Vec<&str> {
    call.args.iter().map(String::as_str).collect()
}

#[test]
fn the_forge_comes_from_the_remotes() {
    let config = "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = https://gitlab.example.com/a/b.git\n\
                  \tfetch = +refs/heads/*:refs/remotes/upstream/*\n[remote \"origin\"]\n\
                  \turl = git@github.com:o/r.git\n[branch \"main\"]\n\tremote = origin\n";
    let remotes = parse_remotes(config);
    assert_eq!(
        remotes,
        [
            (
                "upstream".to_string(),
                "https://gitlab.example.com/a/b.git".to_string()
            ),
            ("origin".to_string(), "git@github.com:o/r.git".to_string()),
        ]
    );
    // origin first.
    assert_eq!(detect(&remotes, false), Some(Forge::GitHub));
    assert_eq!(remote_of(&remotes, Forge::GitLab), "upstream");
    let gitlab = [("origin".to_string(), "git@gitlab.com:g/p.git".to_string())];
    assert_eq!(detect(&gitlab, true), Some(Forge::GitLab));
    assert_eq!(detect(&[], true), Some(Forge::GitHub));
    assert_eq!(detect(&[], false), None);
}

#[test]
fn a_worktree_reads_the_remotes_of_its_repository() {
    let dir = std::env::temp_dir().join(format!("atelier-forge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let main_git = dir.join("main").join(".git");
    let worktree_git = main_git.join("worktrees").join("w");
    std::fs::create_dir_all(&worktree_git).unwrap();
    std::fs::create_dir_all(dir.join("w")).unwrap();
    std::fs::write(
        main_git.join("config"),
        "[remote \"origin\"]\n\turl = https://gitlab.com/g/p.git\n",
    )
    .unwrap();
    std::fs::write(worktree_git.join("commondir"), "../..\n").unwrap();
    std::fs::write(
        dir.join("w").join(".git"),
        format!("gitdir: {}\n", worktree_git.display()),
    )
    .unwrap();
    let remotes = remotes(&dir.join("w"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(detect(&remotes, false), Some(Forge::GitLab));
}

#[test]
fn the_list_is_asked_with_its_filters() {
    let gh = list_args(Forge::GitHub, Filter::ReviewRequested, StateFilter::Merged);
    assert_eq!(
        gh,
        [
            "pr",
            "list",
            "--limit",
            "100",
            "--state",
            "merged",
            "--json",
            LIST_FIELDS,
            "--search",
            "review-requested:@me"
        ]
    );
    let mine = list_args(Forge::GitHub, Filter::Mine, StateFilter::Open);
    assert!(mine.ends_with(&["--author".to_string(), "@me".to_string()]));
    let glab = list_args(Forge::GitLab, Filter::Mine, StateFilter::Closed);
    assert_eq!(
        glab,
        [
            "mr",
            "list",
            "--output",
            "json",
            "--per-page",
            "100",
            "--closed",
            "--author=@me"
        ]
    );
}

#[test]
fn reads_the_pull_requests_of_github() {
    let out = r#"[{"number": 7, "title": "Rebase", "author": {"login": "ana"},
        "headRefName": "feat/rebase", "baseRefName": "main", "state": "OPEN", "isDraft": true,
        "reviewDecision": "APPROVED", "url": "https://github.com/o/r/pull/7",
        "updatedAt": "2026-12-01T10:00:00Z",
        "statusCheckRollup": [
            {"__typename": "CheckRun", "status": "COMPLETED", "conclusion": "SUCCESS"},
            {"__typename": "StatusContext", "state": "PENDING"}]},
        {"number": 8, "title": "Fix", "author": {"login": "bob"}, "headRefName": "fix",
        "baseRefName": "main", "state": "MERGED", "isDraft": false, "reviewDecision": "",
        "url": "u", "updatedAt": "", "statusCheckRollup": []}]"#;
    let list = parse_github_list(out).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].number, 7);
    assert_eq!(list[0].author, "ana");
    assert!(list[0].draft);
    assert_eq!(list[0].checks, Checks::Pending);
    assert_eq!(list[1].checks, Checks::None);
    let failing = serde_json::json!([
        {"status": "COMPLETED", "conclusion": "SUCCESS"},
        {"status": "COMPLETED", "conclusion": "FAILURE"}
    ]);
    assert_eq!(github_checks(Some(&failing)), Checks::Failing);
    let passing = serde_json::json!([{"state": "SUCCESS"}]);
    assert_eq!(github_checks(Some(&passing)), Checks::Passing);
    assert!(parse_github_list("not json").is_err());
}

#[test]
fn reads_the_merge_requests_of_gitlab() {
    let out = r#"[{"iid": 12, "title": "Draft: MR", "author": {"username": "ana"},
        "source_branch": "feat", "target_branch": "main", "state": "opened", "draft": true,
        "web_url": "https://gitlab.com/g/p/-/merge_requests/12", "updated_at": "2026-12-01",
        "head_pipeline": {"status": "failed"}},
        {"iid": 13, "title": "Done", "author": {"username": "bob"}, "source_branch": "b",
        "target_branch": "main", "state": "merged", "web_url": "u", "updated_at": ""}]"#;
    let list = parse_gitlab_list(out).unwrap();
    assert_eq!(list[0].number, 12);
    assert_eq!(list[0].state, "OPEN");
    assert_eq!(list[0].checks, Checks::Failing);
    assert_eq!(list[1].state, "MERGED");
    assert_eq!(list[1].checks, Checks::None);
}

#[test]
fn reads_a_merge_request_of_gitlab_with_its_discussions() {
    let mr = r#"{"iid": 12, "title": "MR", "description": "Some **text**",
        "author": {"username": "ana"}, "source_branch": "feat", "target_branch": "main",
        "state": "opened", "web_url": "w",
        "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1"}}"#;
    let discussions = r#"[
        {"notes": [{"body": "Looks good", "author": {"username": "bob"}, "created_at": "2026-12-01", "system": false}]},
        {"notes": [{"body": "added 1 commit", "author": {"username": "ana"}, "system": true}]},
        {"notes": [{"body": "Why?", "author": {"username": "bob"}, "created_at": "2026-12-02",
                    "position": {"new_path": "src/a.rs", "new_line": 4}},
                   {"body": "Because", "author": {"username": "ana"}, "created_at": "2026-12-03"}]}]"#;
    let diffs = r#"[{"old_path": "src/old.rs", "new_path": "src/a.rs",
        "diff": "@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n"}]"#;
    let approvals = r#"{"approved": true, "approved_by": [{"user": {"username": "bob"}}]}"#;
    let pull = parse_gitlab_pull(mr, discussions, diffs, approvals).unwrap();
    assert_eq!(pull.number, 12);
    assert_eq!(pull.body, "Some **text**");
    assert_eq!(pull.decision, "APPROVED");
    assert_eq!(pull.reviews[0].author, "bob");
    assert_eq!(pull.comments.len(), 1, "system notes are left out");
    assert_eq!(pull.threads.len(), 1);
    assert_eq!(pull.threads[0].line, Some(4));
    assert_eq!(pull.threads[0].comments.len(), 2);
    assert_eq!(
        pull.files,
        [FileChange {
            path: "src/a.rs".into(),
            old_path: Some("src/old.rs".into()),
            additions: 2,
            deletions: 1,
        }]
    );
    assert_eq!(
        (
            pull.base_oid.as_str(),
            pull.start_oid.as_str(),
            pull.head_oid.as_str()
        ),
        ("b1", "s1", "h1")
    );
}

#[test]
fn actions_are_command_lines_of_gh_and_glab() {
    assert_eq!(args(&checkout(Forge::GitHub, 7)), ["pr", "checkout", "7"]);
    assert_eq!(args(&checkout(Forge::GitLab, 7)), ["mr", "checkout", "7"]);
    let c = comment(Forge::GitHub, 7, "Nice");
    assert_eq!(args(&c), ["pr", "comment", "7", "--body-file", "-"]);
    assert_eq!(c.input.as_deref(), Some("Nice"));
    assert_eq!(
        args(&comment(Forge::GitLab, 7, "Nice")),
        ["mr", "note", "7", "--message", "Nice"]
    );
    assert_eq!(
        args(&merge(Forge::GitHub, 7, MergeMethod::Squash, true)),
        ["pr", "merge", "7", "--squash", "--delete-branch"]
    );
    assert_eq!(
        args(&merge(Forge::GitHub, 7, MergeMethod::Merge, false)),
        ["pr", "merge", "7", "--merge"]
    );
    assert_eq!(
        args(&merge(Forge::GitLab, 7, MergeMethod::Merge, true)),
        ["mr", "merge", "7", "--yes", "--remove-source-branch"]
    );
    assert_eq!(args(&close(Forge::GitLab, 7)), ["mr", "close", "7"]);
    let create_gh = create(Forge::GitHub, "feat", "main", "Title", "Body", true);
    assert_eq!(
        args(&create_gh),
        [
            "pr",
            "create",
            "--head",
            "feat",
            "--base",
            "main",
            "--title",
            "Title",
            "--body-file",
            "-",
            "--draft"
        ]
    );
    assert_eq!(create_gh.input.as_deref(), Some("Body"));
    let create_glab = create(Forge::GitLab, "feat", "main", "Title", "Body", false);
    assert_eq!(
        args(&create_glab),
        [
            "mr",
            "create",
            "--source-branch",
            "feat",
            "--target-branch",
            "main",
            "--title",
            "Title",
            "--description",
            "Body",
            "--yes"
        ]
    );
}

#[test]
fn a_review_carries_its_comments_on_lines() {
    let lines = [
        LineComment {
            path: "src/a.rs".into(),
            line: 4,
            old_side: false,
            body: "Rename".into(),
        },
        LineComment {
            path: "src/a.rs".into(),
            line: 2,
            old_side: true,
            body: "Keep".into(),
        },
    ];
    let gh = review(
        Forge::GitHub,
        7,
        Verdict::RequestChanges,
        "A few things",
        &lines,
        ("", "", ""),
    );
    assert_eq!(gh.len(), 1);
    assert_eq!(
        args(&gh[0]),
        [
            "api",
            "--method",
            "POST",
            "repos/{owner}/{repo}/pulls/7/reviews",
            "--input",
            "-"
        ]
    );
    let payload: serde_json::Value = serde_json::from_str(gh[0].input.as_ref().unwrap()).unwrap();
    assert_eq!(payload["event"], "REQUEST_CHANGES");
    assert_eq!(payload["body"], "A few things");
    assert_eq!(payload["comments"][0]["side"], "RIGHT");
    assert_eq!(payload["comments"][1]["side"], "LEFT");
    assert_eq!(payload["comments"][1]["line"], 2);

    let glab = review(
        Forge::GitLab,
        7,
        Verdict::Approve,
        "",
        &lines[..1],
        ("b1", "s1", "h1"),
    );
    assert_eq!(glab.len(), 2, "the comment on a line, then the approval");
    let discussion = args(&glab[0]);
    assert_eq!(
        &discussion[..4],
        [
            "api",
            "--method",
            "POST",
            "projects/:id/merge_requests/7/discussions"
        ]
    );
    for field in [
        "body=Rename",
        "position[head_sha]=h1",
        "position[new_path]=src/a.rs",
        "position[new_line]=4",
    ] {
        assert!(discussion.contains(&field), "{field}");
    }
    assert_eq!(args(&glab[1]), ["mr", "approve", "7"]);
}

#[test]
fn the_head_of_a_pull_request_has_a_ref_on_the_remote() {
    assert_eq!(Forge::GitHub.head_ref(7), "pull/7/head");
    assert_eq!(Forge::GitLab.head_ref(7), "merge-requests/7/head");
    assert_eq!(
        view_args(Some(7))[..3],
        ["pr".to_string(), "view".into(), "7".into()]
    );
    assert_eq!(view_args(None)[2], "--json");
}
