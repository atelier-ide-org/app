//! GitHub, a sub-plugin of Git: the **Pull Requests** window lists the pull requests of the
//! repository (all, mine, the ones waiting for my review; open, closed or merged) with their
//! checks and their reviews, and opens one: its description, its files with their diffs, its
//! conversation and the conversations of its reviews. From there it is checked out, commented,
//! reviewed (with comments on lines of its diff), merged or closed; a pull request of the branch
//! is created from it too. Everything goes through the command line of the forge, which has the
//! account of the user: `gh` on GitHub, `glab` for the merge requests of GitLab. It also brings
//! the schemas of the workflows of GitHub Actions and of the configuration of Dependabot.

pub mod account;
pub mod forge;
pub mod pull;
mod view;

use crate::i18n::Text;
use crate::languages::json::Schema;
use crate::plugins::builtin::{BuiltinPlugin, Command, Dock, Host, ToolWindow};
use eframe::egui;
use forge::{Filter, Forge, LineComment, MergeMethod, StateFilter, Summary, Verdict};
use pull::Pull;
use std::{
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "github.pull_request",
    title: Text("github.pull_requests"),
    icon: "git/github/icon",
    dock: Dock::Right,
    shortcut: "",
}];

pub static SCHEMAS: [Schema; 2] = [
    Schema {
        name: "GitHub Actions workflow",
        files: &[".github/workflows/*.yml", ".github/workflows/*.yaml"],
        urls: &["https://json.schemastore.org/github-workflow.json"],
        text: include_str!("workflow.schema.json"),
        values: None,
    },
    Schema {
        name: "Dependabot",
        files: &[".github/dependabot.yml", ".github/dependabot.yaml"],
        urls: &["https://json.schemastore.org/dependabot-2.0.json"],
        text: include_str!("dependabot.schema.json"),
        values: None,
    },
];

/// The forge of the project: the one of its remotes, GitHub for a `.github` folder.
pub fn forge_of(root: &Path) -> Option<Forge> {
    forge::detect(&forge::remotes(root), root.join(".github").is_dir())
}

/// The day of a date of GitHub (`2026-10-16T09:12:00Z`).
fn day(date: &str) -> &str {
    date.get(..10).unwrap_or(date)
}

type Job<T> = JoinHandle<Result<T, String>>;
type Fetch = Job<Option<Pull>>;

/// What follows an action that succeeded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    /// Read the pull request shown again (a comment, a review).
    Reload,
    /// Read the list and the pull request again (a merge, a close).
    ReloadAll,
    /// Show the pull request of the branch (one was just created).
    ShowBranch,
    /// The files changed: the IDE reads them again (a checkout).
    Files,
}

/// An action running: what it is called, its job and what follows it.
struct Action {
    label: String,
    job: Job<String>,
    then: Then,
}

/// A dialog of the window.
enum Dialog {
    Merge {
        number: u64,
        base: String,
        method: MergeMethod,
        delete_branch: bool,
    },
    Close {
        number: u64,
    },
    Create {
        branch: String,
        base: String,
        title: String,
        body: String,
        draft: bool,
    },
}

/// What is being written: a comment, a review and its comments on lines.
#[derive(Default)]
struct Draft {
    comment: String,
    review: String,
    lines: Vec<LineComment>,
    /// The line a comment is being written on: (path, line, old side, text).
    on_line: Option<(String, usize, bool, String)>,
}

#[derive(Default)]
pub struct GitHubPlugin {
    root: PathBuf,
    forge: Option<Forge>,
    filter: Filter,
    state: StateFilter,
    search: String,
    list: Option<Result<Vec<Summary>, String>>,
    listing: Option<Job<Vec<Summary>>>,
    /// A pull request is shown rather than the list.
    detail: bool,
    /// The pull request shown: None for the one of the branch checked out.
    shown: Option<u64>,
    fetching: Option<Fetch>,
    pull: Option<Result<Option<Pull>, String>>,
    action: Option<Action>,
    dialog: Option<Dialog>,
    draft: Draft,
    /// A diff being read, opened in a tab of the editor when ready.
    diff_job: Option<Job<crate::diff_tab::DiffRequest>>,
    /// The lines of a file of the pull request, to comment on: being read, then read.
    lines_job: Option<(String, Job<Vec<super::diff::Row>>)>,
    lines: Option<(String, Vec<super::diff::Row>)>,
    markdown: egui_commonmark::CommonMarkCache,
    /// Balloons for the next frame: (title, text, error).
    notices: Vec<(String, String, bool)>,
}

impl GitHubPlugin {
    fn forge(&self) -> Forge {
        self.forge.unwrap_or(Forge::GitHub)
    }

    fn refresh_list(&mut self) {
        if self.listing.is_none() {
            let (root, forge, filter, state) =
                (self.root.clone(), self.forge(), self.filter, self.state);
            self.listing = Some(thread::spawn(move || {
                forge::list(&root, forge, filter, state)
            }));
        }
    }

    fn refresh(&mut self) {
        if self.fetching.is_none() {
            let (root, forge, number) = (self.root.clone(), self.forge(), self.shown);
            self.fetching = Some(thread::spawn(move || forge::fetch(&root, forge, number)));
        }
    }

    /// Shows a pull request: None for the one of the branch.
    fn show(&mut self, number: Option<u64>) {
        if self.shown != number || !self.detail {
            self.pull = None;
            self.fetching = None;
            self.lines = None;
            self.lines_job = None;
            self.draft = Draft::default();
        }
        self.shown = number;
        self.detail = true;
        self.refresh();
    }

    /// Runs calls of the forge one after the other in the background.
    fn run(&mut self, label: String, calls: Vec<forge::Call>, then: Then) {
        if self.action.is_some() {
            return;
        }
        let (root, forge) = (self.root.clone(), self.forge());
        let job = thread::spawn(move || {
            let mut out = String::new();
            for call in &calls {
                out = forge::run(&root, forge, call)?;
            }
            Ok(out)
        });
        self.action = Some(Action { label, job, then });
    }

    fn open_create(&mut self) {
        let git = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            forge::exec(&self.root, "git", &args, None)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let branch = git(&["rev-parse", "--abbrev-ref", "HEAD"]);
        let base = git(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]);
        let base = base
            .split_once('/')
            .map(|(_, b)| b.to_string())
            .unwrap_or_else(|| "main".into());
        if branch.is_empty() || branch == "HEAD" || branch == base {
            self.notices.push((
                tr!("github.create").into(),
                tr!("github.create_needs_branch").into(),
                true,
            ));
            return;
        }
        let title = git(&["log", "-1", "--format=%s"]);
        self.dialog = Some(Dialog::Create {
            branch,
            base,
            title,
            body: String::new(),
            draft: false,
        });
    }

    fn open_diff(&mut self, pull: &Pull, path: String, old_path: Option<String>) {
        let (root, forge, pull) = (self.root.clone(), self.forge(), pull.clone());
        self.diff_job = Some(thread::spawn(move || {
            let (old, new) = forge::file_texts(&root, forge, &pull, &path, old_path.as_deref())?;
            Ok(crate::diff_tab::DiffRequest {
                path,
                left_title: pull.base.clone(),
                right_title: format!("#{}", pull.number),
                old,
                new,
                checks: None,
            })
        }));
    }

    fn open_lines(&mut self, pull: &Pull, path: String, old_path: Option<String>) {
        if self.lines.as_ref().is_some_and(|(p, _)| *p == path) {
            self.lines = None;
            return;
        }
        let (root, forge, pull) = (self.root.clone(), self.forge(), pull.clone());
        let read = path.clone();
        self.lines_job = Some((
            path,
            thread::spawn(move || {
                let (old, new) =
                    forge::file_texts(&root, forge, &pull, &read, old_path.as_deref())?;
                Ok(super::diff::unified(&old, &new, Some(3)))
            }),
        ));
    }

    fn submit_review(&mut self, pull: &Pull, verdict: Verdict) {
        let calls = forge::review(
            self.forge(),
            pull.number,
            verdict,
            &self.draft.review,
            &self.draft.lines,
            (&pull.base_oid, &pull.start_oid, &pull.head_oid),
        );
        self.run(tr!("github.reviewing").into(), calls, Then::Reload);
    }

    fn poll(&mut self, host: &mut dyn Host) {
        for (title, text, error) in std::mem::take(&mut self.notices) {
            host.balloon(&title, text, error);
        }
        if self.listing.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.listing.take()
        {
            self.list = Some(
                job.join()
                    .unwrap_or_else(|_| Err(tr!("github.failed").into())),
            );
        }
        if self.fetching.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.fetching.take()
        {
            self.pull = Some(
                job.join()
                    .unwrap_or_else(|_| Err(tr!("github.failed").into())),
            );
        }
        if self.diff_job.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = self.diff_job.take()
        {
            match job.join() {
                Ok(Ok(request)) => host.open_diff(request),
                Ok(Err(e)) => host.balloon(tr!("github.diff"), e, true),
                Err(_) => {}
            }
        }
        if self
            .lines_job
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
            && let Some((path, job)) = self.lines_job.take()
        {
            match job.join() {
                Ok(Ok(rows)) => self.lines = Some((path, rows)),
                Ok(Err(e)) => host.balloon(tr!("github.diff"), e, true),
                Err(_) => {}
            }
        }
        if self.action.as_ref().is_some_and(|a| a.job.is_finished())
            && let Some(action) = self.action.take()
        {
            let result = action
                .job
                .join()
                .unwrap_or_else(|_| Err(tr!("github.failed").into()));
            match result {
                Ok(out) => {
                    let text = out.trim().lines().last().unwrap_or("").to_string();
                    let text = if text.is_empty() {
                        tr!("github.done").to_string()
                    } else {
                        text
                    };
                    host.balloon(&action.label, text, false);
                    match action.then {
                        Then::Reload => {
                            self.draft = Draft::default();
                            self.refresh();
                        }
                        Then::ReloadAll => {
                            self.refresh();
                            self.refresh_list();
                        }
                        Then::ShowBranch => {
                            self.show(None);
                            self.refresh_list();
                        }
                        Then::Files => host.reload_files(),
                    }
                }
                Err(e) => host.balloon(&action.label, e, true),
            }
        }
    }
}

impl BuiltinPlugin for GitHubPlugin {
    fn id(&self) -> &'static str {
        "github"
    }
    fn parent(&self) -> Option<&'static str> {
        Some("git")
    }
    fn name(&self) -> &'static str {
        tr!("plugin.github.name")
    }
    fn description(&self) -> &'static str {
        tr!("plugin.github.summary")
    }
    fn icon(&self) -> &'static str {
        crate::plugins::builtin::card_icon("github")
    }
    fn applies(&self) -> bool {
        self.forge.is_some()
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }
    fn json_schemas(&self) -> &'static [Schema] {
        &SCHEMAS
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        if self.root != host.root() {
            *self = Self {
                root: host.root().to_path_buf(),
                forge: forge_of(host.root()),
                ..Self::default()
            };
        }
        self.poll(host);
        let busy = self.listing.is_some()
            || self.fetching.is_some()
            || self.action.is_some()
            || self.diff_job.is_some()
            || self.lines_job.is_some();
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn commands(&self) -> Vec<Command> {
        vec![
            Command {
                id: "github.show",
                label: tr!("github.command_show").into(),
            },
            Command {
                id: "github.list",
                label: tr!("github.command_list").into(),
            },
            Command {
                id: "github.create",
                label: tr!("github.command_create").into(),
            },
        ]
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "github.show" => {
                self.show(None);
                host.show_tool_window(&TOOL_WINDOWS[0]);
            }
            "github.list" => {
                self.detail = false;
                self.refresh_list();
                host.show_tool_window(&TOOL_WINDOWS[0]);
            }
            "github.create" => self.open_create(),
            _ => {}
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        if self.detail {
            if self.pull.is_none() {
                self.refresh();
            }
            self.detail_view(ui, host);
        } else {
            if self.list.is_none() {
                self.refresh_list();
            }
            self.list_view(ui);
        }
    }

    fn windows(&mut self, ctx: &egui::Context, _host: &mut dyn Host) {
        self.dialog_window(ctx);
    }
}

#[cfg(test)]
#[path = "../../../../../test/plugins/builtins/git/github/tests.rs"]
mod tests;
