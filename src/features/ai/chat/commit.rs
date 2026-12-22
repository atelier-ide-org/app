//! "Generate commit message with AI" of the Commit window: the diff of the changes to commit (cut
//! when very large, and the model told) and the subjects of the last commits of the repository as
//! examples of its style, sent with the provider and model of Settings for commit messages. The
//! message streams into the field of the Commit window. Conventional Commits are asked for only
//! when the recent history follows them.

use crate::features::ai::{self, ChatRequest, Event, ProviderConfig};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};

/// The most bytes of diff sent.
pub const MAX_DIFF: usize = 60_000;
/// The most tokens of a commit message.
const MAX_TOKENS: u32 = 1024;

/// The diff cut to at most `max` bytes, at the end of a line: the text, and the size of the whole
/// diff when it was cut.
pub fn trim_diff(diff: &str, max: usize) -> (String, Option<usize>) {
    if diff.len() <= max {
        return (diff.to_string(), None);
    }
    let mut end = max;
    while !diff.is_char_boundary(end) {
        end -= 1;
    }
    let end = diff[..end].rfind('\n').map_or(end, |i| i + 1);
    (diff[..end].to_string(), Some(diff.len()))
}

/// Whether most of the recent subjects follow Conventional Commits (`type(scope)!: subject`).
pub fn conventional(subjects: &[String]) -> bool {
    let follows = |s: &&String| {
        let Some((head, rest)) = s.split_once(':') else {
            return false;
        };
        if !rest.starts_with(' ') {
            return false;
        }
        let head = head.strip_suffix('!').unwrap_or(head);
        let kind = match head.split_once('(') {
            Some((kind, scope)) => {
                if !scope.ends_with(')') {
                    return false;
                }
                kind
            }
            None => head,
        };
        !kind.is_empty() && kind.chars().all(|c| c.is_ascii_lowercase())
    };
    let count = subjects.iter().filter(follows).count();
    !subjects.is_empty() && count * 2 > subjects.len()
}

/// The request for a commit message.
pub fn request(
    model: &str,
    diff: &str,
    whole_size: Option<usize>,
    subjects: &[String],
) -> ChatRequest {
    let style = match conventional(subjects) {
        true => {
            "The history of the repository follows Conventional Commits: follow them too \
             (type(scope): subject), with the types and scopes it uses."
        }
        false if subjects.is_empty() => "Write a short subject line in the imperative mood.",
        false => {
            "Follow the style of the recent subjects (language, case, length, prefixes); do not \
             use Conventional Commits types unless they do."
        }
    };
    let system = format!(
        "You write the commit messages of a git repository, in the IDE Atelier. Answer with the \
         commit message only: no explanation, no code fence, no quotes. A subject line of at \
         most 72 characters; then, only when the change needs it, a blank line and a short body \
         saying why. {style}"
    );
    let mut message = String::new();
    if !subjects.is_empty() {
        message.push_str("The last commits of the repository, as examples of its style:\n");
        for subject in subjects {
            message.push_str(&format!("- {subject}\n"));
        }
        message.push('\n');
    }
    match whole_size {
        Some(size) => message.push_str(&format!(
            "The diff of the changes to commit, cut: only its first {} of {size} bytes are \
             shown.\n",
            diff.len()
        )),
        None => message.push_str("The diff of the changes to commit:\n"),
    }
    message.push_str("```diff\n");
    message.push_str(diff.trim_end_matches('\n'));
    message.push_str("\n```");
    ChatRequest {
        model: model.to_string(),
        system: Some(system),
        messages: vec![ai::Message {
            role: ai::Role::User,
            content: message,
        }],
        max_tokens: MAX_TOKENS,
    }
}

/// The message as the model wrote it, without the fence or quotes some put around it.
pub fn clean_message(text: &str) -> String {
    let mut text = text.trim();
    if text.starts_with("```") {
        text = text.split_once('\n').map_or("", |(_, rest)| rest);
        text = text.trim_end().strip_suffix("```").unwrap_or(text);
    }
    let text = text.trim();
    let text = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .filter(|t| !t.contains('"'))
        .unwrap_or(text);
    text.trim().to_string()
}

/// What a frame took from a generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing new.
    Waiting,
    /// The message so far.
    Text(String),
    /// The message, complete.
    Done(String),
    Failed(String),
}

/// A commit message being written.
pub struct Generation {
    events: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    text: String,
}

impl Generation {
    /// Gathers the diff and the recent subjects with `gather` (`git`, on the thread of the
    /// request: the diff of a big change takes a while), then asks for the message.
    pub fn start(
        config: ProviderConfig,
        model: String,
        gather: impl FnOnce() -> Result<(String, Vec<String>), String> + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            let (diff, subjects) = match gather() {
                Ok(found) => found,
                Err(e) => {
                    let _ = tx.send(Event::Error(e));
                    wake();
                    return;
                }
            };
            if diff.trim().is_empty() {
                let _ = tx.send(Event::Error(tr!("ai_chat.nothing_to_describe").to_string()));
                wake();
                return;
            }
            let (diff, whole) = trim_diff(&diff, MAX_DIFF);
            let request = request(&model, &diff, whole, &subjects);
            if flag.load(Ordering::Relaxed) {
                return;
            }
            let provider = ai::provider(&config, ai::api_key(&config.id));
            provider.chat(&request, &flag, &mut |event| {
                let _ = tx.send(event);
                wake();
            });
        });
        Self {
            events,
            cancel,
            text: String::new(),
        }
    }

    /// Takes what came since the last frame.
    pub fn poll(&mut self) -> Step {
        let mut changed = false;
        loop {
            match self.events.try_recv() {
                Ok(Event::Text(piece)) => {
                    self.text.push_str(&piece);
                    changed = true;
                }
                Ok(Event::Done { .. }) => return Step::Done(clean_message(&self.text)),
                Ok(Event::Error(e)) => return Step::Failed(e),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Step::Done(clean_message(&self.text)),
            }
        }
        match changed {
            true => Step::Text(self.text.clone()),
            false => Step::Waiting,
        }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/chat/commit_tests.rs"]
mod tests;
