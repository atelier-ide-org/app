//! The pull requests of the repository, on GitHub with its command line (`gh`) or on GitLab,
//! where they are merge requests, with its own (`glab`). Both have the account of the user:
//! the IDE keeps no token. This module builds their command lines and reads what they answer;
//! [`run`] runs them.

use super::pull::{Comment, FileChange, Pull, Review, Thread};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

/// Where the repository is hosted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Forge {
    GitHub,
    GitLab,
}

impl Forge {
    /// The command line tool of the forge.
    pub fn cli(self) -> &'static str {
        match self {
            Forge::GitHub => "gh",
            Forge::GitLab => "glab",
        }
    }

    /// The message shown when its tool is not installed.
    pub fn missing(self) -> &'static str {
        match self {
            Forge::GitHub => tr!("github.gh_not_found"),
            Forge::GitLab => tr!("github.glab_not_found"),
        }
    }

    /// The ref the remote keeps the head of a pull request under.
    pub fn head_ref(self, number: u64) -> String {
        match self {
            Forge::GitHub => format!("pull/{number}/head"),
            Forge::GitLab => format!("merge-requests/{number}/head"),
        }
    }

    /// The host a remote address must name.
    fn matches(self, url: &str) -> bool {
        let url = url.to_ascii_lowercase();
        match self {
            Forge::GitHub => url.contains("github.com"),
            Forge::GitLab => url.contains("gitlab"),
        }
    }
}

/// The remotes of the repository in `root`: (name, address), read from its configuration.
/// A worktree (`.git` is a file naming its folder) reads the one of its main repository.
pub fn remotes(root: &Path) -> Vec<(String, String)> {
    let dot = root.join(".git");
    let git_dir = if dot.is_file() {
        let Ok(text) = std::fs::read_to_string(&dot) else {
            return Vec::new();
        };
        let Some(dir) = text.trim().strip_prefix("gitdir:") else {
            return Vec::new();
        };
        let dir = root.join(dir.trim());
        match std::fs::read_to_string(dir.join("commondir")) {
            Ok(common) => dir.join(common.trim()),
            Err(_) => dir,
        }
    } else {
        dot
    };
    std::fs::read_to_string(git_dir.join("config"))
        .map(|text| parse_remotes(&text))
        .unwrap_or_default()
}

/// The remotes of a git configuration file.
pub fn parse_remotes(config: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut remote: Option<String> = None;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            remote = line
                .strip_prefix("[remote \"")
                .and_then(|rest| rest.strip_suffix("\"]"))
                .map(str::to_string);
            continue;
        }
        if let (Some(name), Some((key, value))) = (&remote, line.split_once('='))
            && key.trim() == "url"
        {
            found.push((name.clone(), value.trim().to_string()));
        }
    }
    found
}

/// The forge of the remotes, `origin` first; GitHub too for a project with a `.github` folder.
pub fn detect(remotes: &[(String, String)], github_folder: bool) -> Option<Forge> {
    let mut ordered: Vec<&(String, String)> = remotes.iter().collect();
    ordered.sort_by_key(|(name, _)| name != "origin");
    for (_, url) in ordered {
        for forge in [Forge::GitHub, Forge::GitLab] {
            if forge.matches(url) {
                return Some(forge);
            }
        }
    }
    github_folder.then_some(Forge::GitHub)
}

/// The remote on the forge, to fetch the commits of a pull request from.
pub fn remote_of(remotes: &[(String, String)], forge: Forge) -> String {
    remotes
        .iter()
        .find(|(name, url)| name == "origin" && forge.matches(url))
        .or_else(|| remotes.iter().find(|(_, url)| forge.matches(url)))
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| "origin".into())
}

// ---- The list ---------------------------------------------------------------------------------

/// Whose pull requests the list shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    All,
    Mine,
    ReviewRequested,
}

/// The state of the pull requests the list shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StateFilter {
    #[default]
    Open,
    Closed,
    Merged,
    All,
}

/// How the checks of a pull request went.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Checks {
    #[default]
    None,
    Pending,
    Passing,
    Failing,
}

/// A pull request of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub head: String,
    pub base: String,
    /// OPEN, CLOSED or MERGED.
    pub state: String,
    pub draft: bool,
    /// APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED, or empty.
    pub review: String,
    pub checks: Checks,
    pub url: String,
    pub updated: String,
}

const LIST_FIELDS: &str = "number,title,author,headRefName,baseRefName,state,isDraft,\
                           reviewDecision,statusCheckRollup,url,updatedAt";

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

/// The command line that lists the pull requests.
pub fn list_args(forge: Forge, filter: Filter, state: StateFilter) -> Vec<String> {
    match forge {
        Forge::GitHub => {
            let state = match state {
                StateFilter::Open => "open",
                StateFilter::Closed => "closed",
                StateFilter::Merged => "merged",
                StateFilter::All => "all",
            };
            let mut args = strings(&[
                "pr",
                "list",
                "--limit",
                "100",
                "--state",
                state,
                "--json",
                LIST_FIELDS,
            ]);
            match filter {
                Filter::All => {}
                Filter::Mine => args.extend(strings(&["--author", "@me"])),
                Filter::ReviewRequested => {
                    args.extend(strings(&["--search", "review-requested:@me"]))
                }
            }
            args
        }
        Forge::GitLab => {
            let mut args = strings(&["mr", "list", "--output", "json", "--per-page", "100"]);
            match state {
                StateFilter::Open => {}
                StateFilter::Closed => args.push("--closed".into()),
                StateFilter::Merged => args.push("--merged".into()),
                StateFilter::All => args.push("--all".into()),
            }
            match filter {
                Filter::All => {}
                Filter::Mine => args.push("--author=@me".into()),
                Filter::ReviewRequested => args.push("--reviewer=@me".into()),
            }
            args
        }
    }
}

fn text(value: &Value, pointer: &str) -> String {
    match value.pointer(pointer) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn uint(value: &Value, pointer: &str) -> u64 {
    value
        .pointer(pointer)
        .and_then(Value::as_u64)
        .unwrap_or_default()
}

/// How the checks of a pull request of GitHub went, from its `statusCheckRollup`: check runs
/// (a status and a conclusion) and commit statuses (a state).
pub fn github_checks(rollup: Option<&Value>) -> Checks {
    let Some(items) = rollup.and_then(Value::as_array).filter(|a| !a.is_empty()) else {
        return Checks::None;
    };
    let mut pending = false;
    for item in items {
        let conclusion = text(item, "/conclusion");
        let status = text(item, "/status");
        let state = text(item, "/state");
        let failed = matches!(
            conclusion.as_str(),
            "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
        ) || matches!(state.as_str(), "FAILURE" | "ERROR");
        if failed {
            return Checks::Failing;
        }
        pending |= (!status.is_empty() && status != "COMPLETED")
            || matches!(state.as_str(), "PENDING" | "EXPECTED");
    }
    if pending {
        Checks::Pending
    } else {
        Checks::Passing
    }
}

/// How the pipeline of a merge request of GitLab went.
pub fn gitlab_checks(status: &str) -> Checks {
    match status {
        "" => Checks::None,
        "success" => Checks::Passing,
        "failed" | "canceled" => Checks::Failing,
        _ => Checks::Pending,
    }
}

/// The state of a merge request of GitLab, in the words of GitHub.
fn gitlab_state(state: &str) -> String {
    match state {
        "opened" | "locked" => "OPEN",
        "merged" => "MERGED",
        _ => "CLOSED",
    }
    .into()
}

/// The pull requests of `gh pr list --json`.
pub fn parse_github_list(out: &str) -> Result<Vec<Summary>, String> {
    let items: Vec<Value> = serde_json::from_str(out).map_err(|e| e.to_string())?;
    Ok(items
        .iter()
        .map(|p| Summary {
            number: uint(p, "/number"),
            title: text(p, "/title"),
            author: text(p, "/author/login"),
            head: text(p, "/headRefName"),
            base: text(p, "/baseRefName"),
            state: text(p, "/state"),
            draft: p.get("isDraft").and_then(Value::as_bool).unwrap_or(false),
            review: text(p, "/reviewDecision"),
            checks: github_checks(p.get("statusCheckRollup")),
            url: text(p, "/url"),
            updated: text(p, "/updatedAt"),
        })
        .collect())
}

/// The merge requests of `glab mr list --output json`.
pub fn parse_gitlab_list(out: &str) -> Result<Vec<Summary>, String> {
    let items: Vec<Value> = serde_json::from_str(out).map_err(|e| e.to_string())?;
    Ok(items.iter().map(gitlab_summary).collect())
}

fn gitlab_summary(m: &Value) -> Summary {
    let pipeline = ["/head_pipeline/status", "/pipeline/status"]
        .iter()
        .map(|p| text(m, p))
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let draft = m.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || m.get("work_in_progress")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    Summary {
        number: uint(m, "/iid"),
        title: text(m, "/title"),
        author: text(m, "/author/username"),
        head: text(m, "/source_branch"),
        base: text(m, "/target_branch"),
        state: gitlab_state(&text(m, "/state")),
        draft,
        review: String::new(),
        checks: gitlab_checks(&pipeline),
        url: text(m, "/web_url"),
        updated: text(m, "/updated_at"),
    }
}

// ---- A pull request ---------------------------------------------------------------------------

const VIEW_FIELDS: &str = "number,title,url,state,isDraft,reviewDecision,author,headRefName,\
                           baseRefName,reviews,body,comments,files,statusCheckRollup,\
                           headRefOid,baseRefOid";

/// The command line that reads a pull request; None: the one of the branch checked out.
pub fn view_args(number: Option<u64>) -> Vec<String> {
    let mut args = strings(&["pr", "view"]);
    args.extend(number.map(|n| n.to_string()));
    args.extend(strings(&["--json", VIEW_FIELDS]));
    args
}

/// The comments of the conversation of a pull request of `gh pr view --json comments`.
pub fn github_comments(view: &Value) -> Vec<Comment> {
    view.get("comments")
        .and_then(Value::as_array)
        .map(|comments| {
            comments
                .iter()
                .map(|c| Comment {
                    author: text(c, "/author/login"),
                    body: text(c, "/body"),
                    date: text(c, "/createdAt"),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The files of `gh pr view --json files`.
pub fn github_files(view: &Value) -> Vec<FileChange> {
    view.get("files")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .map(|f| FileChange {
                    path: text(f, "/path"),
                    old_path: None,
                    additions: uint(f, "/additions") as usize,
                    deletions: uint(f, "/deletions") as usize,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The endpoints of the API of GitLab a merge request is read from (`glab api`, which puts
/// the project in place of `:id`).
pub fn gitlab_endpoints(number: u64) -> [String; 4] {
    let mr = format!("projects/:id/merge_requests/{number}");
    [
        mr.clone(),
        format!("{mr}/discussions?per_page=100"),
        format!("{mr}/diffs?per_page=100"),
        format!("{mr}/approvals"),
    ]
}

/// A merge request of GitLab from what its endpoints answer (see [`gitlab_endpoints`]).
pub fn parse_gitlab_pull(
    mr: &str,
    discussions: &str,
    diffs: &str,
    approvals: &str,
) -> Result<Pull, String> {
    let mr: Value = serde_json::from_str(mr).map_err(|e| e.to_string())?;
    let summary = gitlab_summary(&mr);
    let approvals: Value = serde_json::from_str(approvals).unwrap_or(Value::Null);
    let reviews: Vec<Review> = approvals
        .get("approved_by")
        .and_then(Value::as_array)
        .map(|by| {
            by.iter()
                .map(|a| Review {
                    author: text(a, "/user/username"),
                    state: "APPROVED".into(),
                    body: String::new(),
                    date: String::new(),
                })
                .collect()
        })
        .unwrap_or_default();
    let decision = if approvals.get("approved").and_then(Value::as_bool) == Some(true) {
        "APPROVED"
    } else if !approvals.is_null() {
        "REVIEW_REQUIRED"
    } else {
        ""
    };
    let mut comments = Vec::new();
    let mut threads = Vec::new();
    let discussions: Vec<Value> = serde_json::from_str(discussions).unwrap_or_default();
    for discussion in &discussions {
        let notes: Vec<&Value> = discussion
            .get("notes")
            .and_then(Value::as_array)
            .map(|n| {
                n.iter()
                    .filter(|n| n.get("system").and_then(Value::as_bool) != Some(true))
                    .collect()
            })
            .unwrap_or_default();
        let Some(first) = notes.first() else { continue };
        let read = |n: &&Value| Comment {
            author: text(n, "/author/username"),
            body: text(n, "/body"),
            date: text(n, "/created_at"),
        };
        let path = text(first, "/position/new_path");
        if path.is_empty() {
            comments.extend(notes.iter().map(read));
        } else {
            threads.push(Thread {
                path,
                line: first
                    .pointer("/position/new_line")
                    .and_then(Value::as_u64)
                    .map(|l| l as usize),
                comments: notes.iter().map(read).collect(),
                url: String::new(),
            });
        }
    }
    threads.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    let diffs: Vec<Value> = serde_json::from_str(diffs).unwrap_or_default();
    let files = diffs
        .iter()
        .map(|d| {
            let diff = text(d, "/diff");
            let count = |sign: char| {
                diff.lines()
                    .filter(|l| {
                        l.starts_with(sign) && !l.starts_with(&format!("{sign}{sign}{sign}"))
                    })
                    .count()
            };
            let (path, old) = (text(d, "/new_path"), text(d, "/old_path"));
            FileChange {
                old_path: (!old.is_empty() && old != path).then_some(old),
                path,
                additions: count('+'),
                deletions: count('-'),
            }
        })
        .collect();
    Ok(Pull {
        number: summary.number,
        title: summary.title,
        url: summary.url,
        state: summary.state,
        draft: summary.draft,
        decision: decision.into(),
        author: summary.author,
        head: summary.head,
        base: summary.base,
        reviews,
        threads,
        body: text(&mr, "/description"),
        comments,
        files,
        checks: summary.checks,
        head_oid: text(&mr, "/diff_refs/head_sha"),
        base_oid: text(&mr, "/diff_refs/base_sha"),
        start_oid: text(&mr, "/diff_refs/start_sha"),
    })
}

// ---- Actions ----------------------------------------------------------------------------------

/// How a pull request is merged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

/// What a review says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Approve,
    RequestChanges,
    Comment,
}

/// A comment of a review on a line of a file: of its new text (`RIGHT`), or of its old one
/// for a removed line (`LEFT`).
#[derive(Clone, Debug, PartialEq)]
pub struct LineComment {
    pub path: String,
    pub line: usize,
    pub old_side: bool,
    pub body: String,
}

/// A command line and what it reads on its input.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub program: &'static str,
    pub args: Vec<String>,
    pub input: Option<String>,
}

impl Call {
    fn new(forge: Forge, args: Vec<String>) -> Self {
        Self {
            program: forge.cli(),
            args,
            input: None,
        }
    }

    fn with_input(mut self, input: String) -> Self {
        self.input = Some(input);
        self
    }
}

pub fn checkout(forge: Forge, number: u64) -> Call {
    let n = number.to_string();
    Call::new(
        forge,
        match forge {
            Forge::GitHub => strings(&["pr", "checkout", &n]),
            Forge::GitLab => strings(&["mr", "checkout", &n]),
        },
    )
}

pub fn comment(forge: Forge, number: u64, body: &str) -> Call {
    let n = number.to_string();
    match forge {
        Forge::GitHub => Call::new(forge, strings(&["pr", "comment", &n, "--body-file", "-"]))
            .with_input(body.into()),
        Forge::GitLab => Call::new(forge, strings(&["mr", "note", &n, "--message", body])),
    }
}

/// The calls of a review: one on GitHub, which takes the verdict, the text and the comments
/// on lines at once; on GitLab, a comment per line (a discussion on the diff, placed by the
/// commits of `refs`: base, start and head), then the text, then the approval.
pub fn review(
    forge: Forge,
    number: u64,
    verdict: Verdict,
    body: &str,
    lines: &[LineComment],
    refs: (&str, &str, &str),
) -> Vec<Call> {
    let n = number.to_string();
    match forge {
        Forge::GitHub => {
            let event = match verdict {
                Verdict::Approve => "APPROVE",
                Verdict::RequestChanges => "REQUEST_CHANGES",
                Verdict::Comment => "COMMENT",
            };
            let comments: Vec<Value> = lines
                .iter()
                .map(|c| {
                    json!({
                        "path": c.path,
                        "line": c.line,
                        "side": if c.old_side { "LEFT" } else { "RIGHT" },
                        "body": c.body,
                    })
                })
                .collect();
            let payload = json!({ "event": event, "body": body, "comments": comments });
            let endpoint = format!("repos/{{owner}}/{{repo}}/pulls/{number}/reviews");
            vec![
                Call::new(
                    forge,
                    strings(&["api", "--method", "POST", &endpoint, "--input", "-"]),
                )
                .with_input(payload.to_string()),
            ]
        }
        Forge::GitLab => {
            let (base, start, head) = refs;
            let endpoint = format!("projects/:id/merge_requests/{number}/discussions");
            let mut calls: Vec<Call> = lines
                .iter()
                .map(|c| {
                    let line_key = if c.old_side {
                        "position[old_line]"
                    } else {
                        "position[new_line]"
                    };
                    let field = |k: &str, v: &str| ["--raw-field".to_string(), format!("{k}={v}")];
                    let mut args = strings(&["api", "--method", "POST", &endpoint]);
                    for (k, v) in [
                        ("body", c.body.as_str()),
                        ("position[position_type]", "text"),
                        ("position[base_sha]", base),
                        ("position[start_sha]", start),
                        ("position[head_sha]", head),
                        ("position[old_path]", c.path.as_str()),
                        ("position[new_path]", c.path.as_str()),
                    ] {
                        args.extend(field(k, v));
                    }
                    args.extend(field(line_key, &c.line.to_string()));
                    Call::new(forge, args)
                })
                .collect();
            let text = match verdict {
                Verdict::RequestChanges if body.trim().is_empty() => {
                    tr!("github.changes_requested").to_string()
                }
                _ => body.trim().to_string(),
            };
            if !text.is_empty() {
                calls.push(comment(forge, number, &text));
            }
            if verdict == Verdict::Approve {
                calls.push(Call::new(forge, strings(&["mr", "approve", &n])));
            }
            calls
        }
    }
}

pub fn merge(forge: Forge, number: u64, method: MergeMethod, delete_branch: bool) -> Call {
    let n = number.to_string();
    let mut args = match forge {
        Forge::GitHub => strings(&["pr", "merge", &n]),
        Forge::GitLab => strings(&["mr", "merge", &n, "--yes"]),
    };
    match (forge, method) {
        (Forge::GitHub, MergeMethod::Merge) => args.push("--merge".into()),
        (_, MergeMethod::Squash) => args.push("--squash".into()),
        (_, MergeMethod::Rebase) => args.push("--rebase".into()),
        (Forge::GitLab, MergeMethod::Merge) => {}
    }
    if delete_branch {
        args.push(
            match forge {
                Forge::GitHub => "--delete-branch",
                Forge::GitLab => "--remove-source-branch",
            }
            .into(),
        );
    }
    Call::new(forge, args)
}

pub fn close(forge: Forge, number: u64) -> Call {
    let n = number.to_string();
    Call::new(
        forge,
        match forge {
            Forge::GitHub => strings(&["pr", "close", &n]),
            Forge::GitLab => strings(&["mr", "close", &n]),
        },
    )
}

/// Opens a pull request of `head` into `base`; the branch is pushed first.
pub fn create(forge: Forge, head: &str, base: &str, title: &str, body: &str, draft: bool) -> Call {
    let mut call = match forge {
        Forge::GitHub => Call::new(
            forge,
            strings(&[
                "pr",
                "create",
                "--head",
                head,
                "--base",
                base,
                "--title",
                title,
                "--body-file",
                "-",
            ]),
        )
        .with_input(body.into()),
        Forge::GitLab => Call::new(
            forge,
            strings(&[
                "mr",
                "create",
                "--source-branch",
                head,
                "--target-branch",
                base,
                "--title",
                title,
                "--description",
                body,
                "--yes",
            ]),
        ),
    };
    if draft {
        call.args.push("--draft".into());
    }
    call
}

// ---- Running ----------------------------------------------------------------------------------

/// Runs a program in `root` without a window; its output, or its error.
pub fn exec(
    root: &Path,
    program: &str,
    args: &[String],
    input: Option<&str>,
) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(root)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Never a prompt nobody would see.
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("NO_COLOR", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        let input = input.as_bytes().to_vec();
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if error.is_empty() {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        } else {
            error
        })
    }
}

/// Runs a call of the forge; a clear message when its tool is not installed.
pub fn run(root: &Path, forge: Forge, call: &Call) -> Result<String, String> {
    let program = which(call.program).ok_or_else(|| forge.missing().to_string())?;
    exec(root, &program, &call.args, call.input.as_deref())
}

/// Runs the tool of the forge with these arguments.
pub fn cli(root: &Path, forge: Forge, args: &[String]) -> Result<String, String> {
    run(
        root,
        forge,
        &Call {
            program: forge.cli(),
            args: args.to_vec(),
            input: None,
        },
    )
}

/// The path of a program of the PATH (with `.exe` on Windows), None when it is not there.
fn which(program: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{program}.exe"), format!("{program}.cmd")]
    } else {
        vec![program.to_string()]
    };
    std::env::split_paths(&path)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

/// The list of pull requests.
pub fn list(
    root: &Path,
    forge: Forge,
    filter: Filter,
    state: StateFilter,
) -> Result<Vec<Summary>, String> {
    let out = cli(root, forge, &list_args(forge, filter, state))?;
    match forge {
        Forge::GitHub => parse_github_list(&out),
        Forge::GitLab => parse_gitlab_list(&out),
    }
}

/// A pull request with its conversation; None: the one of the branch checked out.
pub fn fetch(root: &Path, forge: Forge, number: Option<u64>) -> Result<Option<Pull>, String> {
    match forge {
        Forge::GitHub => super::pull::fetch_number(root, number),
        Forge::GitLab => {
            let number = match number {
                Some(n) => n,
                None => {
                    let out = match cli(root, forge, &strings(&["mr", "view", "--output", "json"]))
                    {
                        Ok(out) => out,
                        Err(e)
                            if e.contains("no open merge request") || e.contains("not found") =>
                        {
                            return Ok(None);
                        }
                        Err(e) => return Err(e),
                    };
                    let mr: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
                    uint(&mr, "/iid")
                }
            };
            let [mr, discussions, diffs, approvals] = gitlab_endpoints(number);
            let api = |endpoint: &str| cli(root, forge, &strings(&["api", endpoint]));
            let mr = api(&mr)?;
            let discussions = api(&discussions).unwrap_or_else(|_| "[]".into());
            let diffs = api(&diffs).unwrap_or_else(|_| "[]".into());
            let approvals = api(&approvals).unwrap_or_else(|_| "null".into());
            parse_gitlab_pull(&mr, &discussions, &diffs, &approvals).map(Some)
        }
    }
}

/// The text of a file before and after a pull request: at the commit its branch started from
/// (the merge base) and at its head. The commits are fetched from the remote when missing.
pub fn file_texts(
    root: &Path,
    forge: Forge,
    pull: &Pull,
    path: &str,
    old_path: Option<&str>,
) -> Result<(String, String), String> {
    let git = |args: &[&str]| exec(root, "git", &strings(args), None);
    if pull.head_oid.is_empty() {
        return Err(tr!("github.no_commits").into());
    }
    let head = pull.head_oid.clone();
    let present = |oid: &str| git(&["cat-file", "-e", &format!("{oid}^{{commit}}")]).is_ok();
    let remote = remote_of(&remotes(root), forge);
    if !present(&head) {
        git(&["fetch", "--no-tags", &remote, &forge.head_ref(pull.number)])?;
    }
    let base = match forge {
        Forge::GitLab if !pull.base_oid.is_empty() => pull.base_oid.clone(),
        _ => {
            if !pull.base_oid.is_empty() && !present(&pull.base_oid) {
                let _ = git(&["fetch", "--no-tags", &remote, &pull.base]);
            }
            let tip = if pull.base_oid.is_empty() {
                format!("{remote}/{}", pull.base)
            } else {
                pull.base_oid.clone()
            };
            git(&["merge-base", &tip, &head])?.trim().to_string()
        }
    };
    let show = |rev: &str, path: &str| git(&["show", &format!("{rev}:{path}")]).unwrap_or_default();
    Ok((show(&base, old_path.unwrap_or(path)), show(&head, path)))
}

/// Pushes the branch checked out to the remote of the forge, and makes it its upstream.
pub fn push(root: &Path, forge: Forge, branch: &str) -> Result<String, String> {
    let remote = remote_of(&remotes(root), forge);
    exec(
        root,
        "git",
        &strings(&["push", "--set-upstream", &remote, branch]),
        None,
    )
}

#[cfg(test)]
#[path = "../../../../../test/plugins/builtins/git/github/forge/tests.rs"]
mod tests;
