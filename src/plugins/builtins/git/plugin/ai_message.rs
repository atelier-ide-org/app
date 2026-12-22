//! "Generate commit message with AI" of the Commit window: the button next to the message, and
//! the message streaming into the field (`features::ai::chat::commit`).

use super::*;
use crate::features::ai::{self, Use, chat::commit};
use crate::ui as kit;

/// Paths given to `git diff` on its command line at most: more, and the whole diff is read.
const MAX_PATHS: usize = 200;
/// Lines of a new file shown in the diff at most.
const NEW_FILE_LINES: usize = 200;

/// The diff of the changes to commit, as `git diff HEAD` gives it, with the files not yet tracked
/// shown as added; and the subjects of the last ten commits.
fn gather(git: &Repo, changes: &[Change]) -> Result<(String, Vec<String>), String> {
    let tracked: Vec<&str> = changes
        .iter()
        .filter(|c| c.kind != Kind::Untracked)
        .map(|c| c.path.as_str())
        .collect();
    let has_head = git.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
    let mut diff = String::new();
    if !tracked.is_empty() {
        let mut args = vec!["diff", "--no-color", "--no-ext-diff"];
        // Before the first commit, the index is what there is to commit.
        args.push(if has_head { "HEAD" } else { "--cached" });
        if tracked.len() <= MAX_PATHS {
            args.push("--");
            args.extend(tracked.iter().copied());
        }
        diff = git.read(&args).map_err(|e| e.to_string())?;
    }
    for change in changes.iter().filter(|c| c.kind == Kind::Untracked) {
        let Ok(text) = std::fs::read_to_string(git.abs(&change.path)) else {
            continue;
        };
        diff.push_str(&format!(
            "diff --git a/{0} b/{0}\nnew file\n--- /dev/null\n+++ b/{0}\n",
            change.path
        ));
        for line in text.lines().take(NEW_FILE_LINES) {
            diff.push('+');
            diff.push_str(line);
            diff.push('\n');
        }
    }
    let subjects = match has_head {
        true => git
            .read(&["log", "-10", "--no-merges", "--format=%s"])
            .map(|out| out.lines().map(str::to_string).collect())
            .unwrap_or_default(),
        false => Vec::new(),
    };
    Ok((diff, subjects))
}

impl GitPlugin {
    /// The button next to the commit message: it writes the message, or stops writing it.
    pub(super) fn ai_message_button(&mut self, ui: &mut egui::Ui) {
        if self.ai_message.is_some() {
            if kit::icon_button(ui, "stop", tr!("ai_chat.stop_generating")).clicked()
                && let Some((generation, _)) = self.ai_message.take()
            {
                generation.stop();
            }
            return;
        }
        if !kit::icon_button(ui, "aiAssistant", tr!("ai_chat.generate_commit_message")).clicked() {
            return;
        }
        let Some((config, model)) = ai::for_use(Use::CommitMessage) else {
            self.toast(tr!("ai_chat.commit_not_set_up"), true);
            return;
        };
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let changes = self.checked();
        if changes.is_empty() && self.snap.state == State::Clean {
            self.toast(tr!("ai_chat.nothing_to_describe"), true);
            return;
        }
        let ctx = ui.ctx().clone();
        let generation = commit::Generation::start(
            config,
            model,
            move || gather(&repo, &changes),
            move || ctx.request_repaint(),
        );
        self.ai_message = Some((generation, self.message.clone()));
    }

    /// Takes what the model wrote since the last frame into the message.
    pub(super) fn poll_ai_message(&mut self, ctx: &egui::Context) {
        let Some((generation, before)) = &mut self.ai_message else {
            return;
        };
        match generation.poll() {
            commit::Step::Waiting => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100))
            }
            commit::Step::Text(text) => self.message = text,
            commit::Step::Done(text) => {
                self.message = match text.is_empty() {
                    true => std::mem::take(before),
                    false => text,
                };
                self.ai_message = None;
            }
            commit::Step::Failed(error) => {
                self.message = std::mem::take(before);
                self.ai_message = None;
                self.toast(error, true);
            }
        }
    }
}
