//! The GitHub account, in the Clone dialog of Git: whether the GitHub CLI (`gh`) is signed in,
//! signing in from the IDE, and the repositories of the account, to clone one without looking
//! for its address. Signing in is the one of `gh` (`gh auth login --web`): it gives a code to
//! type on a page of github.com that it opens in the browser, keeps the token itself, and makes
//! Git use it (`gh auth setup-git`), so that a private repository clones without a password.

use crate::ui;
use eframe::egui::{self, FontId, RichText};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

/// Where the code of a sign-in is typed.
const DEVICE_PAGE: &str = "https://github.com/login/device";

/// A repository the account can clone.
#[derive(Clone, Debug, PartialEq)]
pub struct Repository {
    /// `owner/name`.
    pub name: String,
    pub url: String,
    pub private: bool,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Status {
    /// `gh` is not installed.
    NoCli,
    SignedOut,
    /// With the login of the account.
    SignedIn(String),
}

/// A sign-in that goes on: `gh` waits for the code to be typed in the browser.
struct SignIn {
    child: Arc<Mutex<Option<Child>>>,
    /// The code `gh` gave, once it said it.
    code: Arc<Mutex<Option<String>>>,
    /// Ends when `gh` does: an error, or nothing.
    done: JoinHandle<Option<String>>,
}

#[derive(Default)]
pub struct Account {
    status: Option<Status>,
    checking: Option<JoinHandle<Status>>,
    sign_in: Option<SignIn>,
    /// Why the last sign-in failed.
    error: Option<String>,
    repositories: Option<Result<Vec<Repository>, String>>,
    listing: Option<JoinHandle<Result<Vec<Repository>, String>>>,
    filter: String,
}

fn gh(args: &[&str]) -> Command {
    let mut command = Command::new("gh");
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        command.creation_flags(0x0800_0000);
    }
    command
}

fn status() -> Status {
    match gh(&["api", "user", "--jq", ".login"]).output() {
        Err(_) => Status::NoCli,
        Ok(output) if output.status.success() => {
            Status::SignedIn(String::from_utf8_lossy(&output.stdout).trim().to_string())
        }
        Ok(_) => Status::SignedOut,
    }
}

/// The repositories of the account, its own and those it works on, the last pushed first.
fn repositories() -> Result<Vec<Repository>, String> {
    let output = gh(&["api", "user/repos?per_page=100&sort=pushed"])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(read_repositories(&String::from_utf8_lossy(&output.stdout)))
}

fn read_repositories(json: &str) -> Vec<Repository> {
    let list: Value = serde_json::from_str(json).unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    (list.as_array().into_iter().flatten())
        .map(|repository| Repository {
            name: text(&repository["full_name"]),
            url: text(&repository["clone_url"]),
            private: repository["private"].as_bool().unwrap_or(false),
            description: text(&repository["description"]),
        })
        .filter(|repository| !repository.url.is_empty())
        .collect()
}

/// The code of a sign-in in what `gh` says (`! First copy your one-time code: 1A2B-3C4D`).
fn one_time_code(line: &str) -> Option<String> {
    line.split_whitespace()
        .find(|word| {
            let parts: Vec<&str> = word.split('-').collect();
            parts.len() == 2
                && parts
                    .iter()
                    .all(|part| part.len() == 4 && part.chars().all(|c| c.is_ascii_alphanumeric()))
                && word
                    .chars()
                    .any(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && word.to_uppercase() == *word
        })
        .map(str::to_string)
}

impl SignIn {
    fn start(wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let mut child = gh(&[
            "auth",
            "login",
            "--hostname",
            "github.com",
            "--git-protocol",
            "https",
            "--web",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
        // Asked to press Enter before the browser opens, `gh` goes on.
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b"\n");
        }
        let said = child.stderr.take();
        let child = Arc::new(Mutex::new(Some(child)));
        let code = Arc::new(Mutex::new(None));
        let (running, found) = (child.clone(), code.clone());
        let done = thread::spawn(move || {
            let mut last = String::new();
            for line in said
                .into_iter()
                .flat_map(|said| BufReader::new(said).lines())
            {
                let Ok(line) = line else { break };
                if let Some(code) = one_time_code(&line) {
                    *found.lock().unwrap_or_else(|e| e.into_inner()) = Some(code);
                    wake();
                }
                if !line.trim().is_empty() {
                    last = line.trim().to_string();
                }
            }
            // None: the sign-in was cancelled, its process taken away.
            let child = running.lock().unwrap_or_else(|e| e.into_inner()).take();
            let failed = match child.map(|mut child| child.wait()) {
                Some(Ok(status)) if status.success() => {
                    // Git asks `gh` for the token from now on.
                    let _ = gh(&["auth", "setup-git", "--hostname", "github.com"]).output();
                    None
                }
                Some(_) => Some(last),
                None => Some(String::new()),
            };
            wake();
            failed
        });
        Ok(Self { child, code, done })
    }

    fn cancel(&self) {
        if let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Account {
    fn drop(&mut self) {
        if let Some(sign_in) = &self.sign_in {
            sign_in.cancel();
        }
    }
}

impl Account {
    /// What ended since the last frame.
    fn poll(&mut self) {
        if self.checking.as_ref().is_some_and(JoinHandle::is_finished) {
            self.status = self.checking.take().and_then(|job| job.join().ok());
        }
        if self.sign_in.as_ref().is_some_and(|s| s.done.is_finished()) {
            let failed = (self.sign_in.take()).and_then(|sign_in| sign_in.done.join().ok()?);
            self.error = failed.filter(|message| !message.is_empty());
            // Signed in or not: asked again.
            self.status = None;
            self.repositories = None;
        }
        if self.listing.as_ref().is_some_and(JoinHandle::is_finished) {
            self.repositories = self.listing.take().and_then(|job| job.join().ok());
        }
    }

    /// The part of the Clone dialog about GitHub. A repository chosen there fills `url`.
    pub fn ui(&mut self, ui: &mut egui::Ui, url: &mut String) {
        self.poll();
        let t = ui::theme(ui.ctx());
        let wake = {
            let ctx = ui.ctx().clone();
            move || ctx.request_repaint()
        };
        if self.status.is_none() && self.checking.is_none() && self.sign_in.is_none() {
            let wake = wake.clone();
            self.checking = Some(thread::spawn(move || {
                let status = status();
                wake();
                status
            }));
        }
        ui.add_space(6.0);
        ui.label(RichText::new("GitHub").font(ui::semibold(13.0)));
        if let Some(sign_in) = &self.sign_in {
            let code = sign_in
                .code
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let mut cancel = false;
            match code {
                Some(code) => {
                    ui.label(RichText::new(tr!("github.sign_in_code")).color(t.text_secondary));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&code).font(FontId::monospace(22.0)));
                        if ui::button(ui, tr!("github.copy_code")).clicked() {
                            ui.ctx().copy_text(code.clone());
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.hyperlink_to(tr!("github.open_page"), DEVICE_PAGE);
                        ui.spinner();
                        cancel = ui.link(tr!("github.cancel_sign_in")).clicked();
                    });
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(tr!("github.signing_in")).color(t.text_secondary));
                        cancel = ui.link(tr!("github.cancel_sign_in")).clicked();
                    });
                }
            }
            if cancel {
                sign_in.cancel();
            }
            return;
        }
        match self.status.clone() {
            None => {
                ui.spinner();
            }
            Some(Status::NoCli) => {
                ui.label(RichText::new(tr!("github.gh_not_found")).color(t.text_secondary));
            }
            Some(Status::SignedOut) => {
                if let Some(error) = &self.error {
                    ui.label(RichText::new(error).color(t.error));
                }
                ui.horizontal(|ui| {
                    if ui::button(ui, tr!("github.sign_in")).clicked() {
                        self.error = None;
                        match SignIn::start(wake.clone()) {
                            Ok(sign_in) => self.sign_in = Some(sign_in),
                            Err(error) => self.error = Some(error),
                        }
                    }
                    ui.label(RichText::new(tr!("github.sign_in_hint")).color(t.text_secondary));
                });
            }
            Some(Status::SignedIn(login)) => {
                ui.label(
                    RichText::new(trf!("github.signed_in_as", login = login))
                        .color(t.text_secondary),
                );
                if self.repositories.is_none() && self.listing.is_none() {
                    let wake = wake.clone();
                    self.listing = Some(thread::spawn(move || {
                        let found = repositories();
                        wake();
                        found
                    }));
                }
                self.repositories_ui(ui, url);
            }
        }
    }

    fn repositories_ui(&mut self, ui: &mut egui::Ui, url: &mut String) {
        let t = ui::theme(ui.ctx());
        let found = match &self.repositories {
            None => {
                ui.spinner();
                return;
            }
            Some(Err(error)) => {
                ui.label(RichText::new(error).color(t.error));
                return;
            }
            Some(Ok(found)) => found,
        };
        ui::search_field(
            ui,
            &mut self.filter,
            tr!("github.find_repository"),
            ui.available_width(),
        );
        let wanted = self.filter.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("github_repositories")
            .max_height(170.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut shown = 0;
                for repository in found {
                    if !repository.name.to_lowercase().contains(&wanted) {
                        continue;
                    }
                    shown += 1;
                    let (rect, response) = ui::row(ui, *url == repository.url);
                    let end = ui::paint_text(
                        ui,
                        rect,
                        rect.left() + 8.0,
                        &repository.name,
                        t.text,
                        FontId::proportional(13.0),
                    );
                    let note = if repository.private {
                        tr!("github.private").to_string()
                    } else {
                        repository.description.clone()
                    };
                    ui::paint_text(
                        ui,
                        rect,
                        end + 10.0,
                        &note,
                        t.text_secondary,
                        FontId::proportional(12.0),
                    );
                    if response.clicked() {
                        *url = repository.url.clone();
                    }
                }
                if shown == 0 {
                    ui.label(RichText::new(tr!("github.no_repository")).color(t.text_secondary));
                }
            });
    }
}

#[cfg(test)]
#[path = "../../../../../test/plugins/builtins/git/github/account/tests.rs"]
mod tests;
