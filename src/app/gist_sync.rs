//! The settings synced through a private Gist of the user's own GitHub account, as IntelliJ's
//! Settings Sync does with a JetBrains account. The Gist has two files: `atelier-settings.json`,
//! the bundle of the settings (the one of the export, see `portable`: never an API key, a token
//! or what belongs to the machine), and `atelier-sync.json`, when and from which machine it was
//! written. Everything goes through the GitHub CLI (`gh api`), which has the account of the
//! user, on a thread of its own: a frame never waits for GitHub.
//!
//! The rules are the ones of the sync folder: at the start, the bundle of the Gist is taken
//! when it is newer than what this machine last took or wrote and comes from another machine;
//! when the settings change, they are written to the Gist a little later, the changes of those
//! seconds together. Before a bundle of the Gist is taken, the settings of this machine are kept
//! in the data folder (`settings-backup-<time>.json`, the last five), and a notification can
//! put them back.

use super::{Ide, portable};
use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The description of the Gist, by which the one of an account is found again.
pub const DESCRIPTION: &str = "Atelier IDE settings";
/// When and from where the bundle was written.
pub const SYNC_FILE: &str = "atelier-sync.json";
/// How long a change of the settings waits for the next ones before they are written.
pub const DEBOUNCE: Duration = Duration::from_secs(10);
/// The backups of the settings kept before a bundle of the Gist is taken.
pub const KEEP_BACKUPS: usize = 5;
const BACKUP_PREFIX: &str = "settings-backup-";

/// What the machine keeps about the Gist, in its settings but never in the bundle.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct State {
    /// The settings are synced through a Gist.
    pub on: bool,
    /// The Gist, once created or chosen.
    pub id: Option<String>,
    /// A random name of this machine (not its host name), to tell its own writes from the
    /// others'.
    pub machine: String,
    /// The `updated` of the bundle this machine last took or wrote, in milliseconds since 1970.
    pub last: u64,
    /// The hash of the bundle of this machine at that moment: an unchanged bundle is not
    /// written again.
    pub hash: String,
}

/// Why `gh` could not be run.
#[derive(Clone, Debug, PartialEq)]
pub enum RunError {
    /// `gh` is not installed.
    Missing,
    /// What it said when it failed.
    Failed(String),
}

/// Runs `gh` with arguments and what it reads; the tests give their own.
pub trait Runner: Send + Sync {
    fn run(&self, args: &[&str], input: Option<&str>) -> Result<String, RunError>;
}

/// The GitHub CLI.
pub struct Gh;

impl Runner for Gh {
    fn run(&self, args: &[&str], input: Option<&str>) -> Result<String, RunError> {
        let mut command = Command::new("gh");
        command
            .args(args)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => RunError::Missing,
            _ => RunError::Failed(e.to_string()),
        })?;
        if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
            // Written on the side: `gh` may speak before it has read everything.
            let text = text.to_owned();
            thread::spawn(move || {
                let _ = stdin.write_all(text.as_bytes());
            });
        }
        let output = child
            .wait_with_output()
            .map_err(|e| RunError::Failed(e.to_string()))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let said = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(RunError::Failed(if said.is_empty() {
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            } else {
                said
            }))
        }
    }
}

/// The GitHub account `gh` is signed in to.
#[derive(Clone, Debug, PartialEq)]
pub enum Account {
    NoCli,
    /// With what `gh` said.
    SignedOut(String),
    /// With the login of the account.
    SignedIn(String),
}

pub fn account(runner: &dyn Runner) -> Account {
    match runner.run(&["api", "user", "--jq", ".login"], None) {
        Ok(login) if !login.trim().is_empty() => Account::SignedIn(login.trim().to_string()),
        Ok(_) => Account::SignedOut(String::new()),
        Err(RunError::Missing) => Account::NoCli,
        Err(RunError::Failed(said)) => Account::SignedOut(said),
    }
}

fn failed(error: RunError) -> String {
    match error {
        RunError::Missing => tr!("gist_no_gh").to_string(),
        RunError::Failed(said) => said,
    }
}

/// The file `atelier-sync.json`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Meta {
    /// When the bundle was written, in milliseconds since 1970.
    pub updated: u64,
    /// The random name of the machine that wrote it.
    pub machine: String,
    /// The version of the IDE that wrote it.
    pub version: String,
}

/// The body of an update of the Gist: its description and its two files.
pub fn update_body(bundle: &str, meta: &Meta) -> Value {
    json!({
        "description": DESCRIPTION,
        "files": {
            portable::FILE: {"content": bundle},
            SYNC_FILE: {"content": serde_json::to_string_pretty(meta).unwrap_or_default()},
        },
    })
}

/// The body of the creation of the Gist: secret.
pub fn create_body(bundle: &str, meta: &Meta) -> Value {
    let mut body = update_body(bundle, meta);
    body["public"] = json!(false);
    body
}

/// A name of Gist: hexadecimal, which nothing can turn into another path of the API.
pub fn valid_id(id: &str) -> bool {
    (6..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit())
}

/// The Gist of what the user pasted: its id, or its address
/// (`https://gist.github.com/<user>/<id>`, `…/<id>.git`, `git@gist.github.com:<id>.git`).
pub fn parse_gist_ref(input: &str) -> Option<String> {
    let text = input.trim();
    let text = text.split(['#', '?']).next()?.trim_end_matches('/');
    let text = text.strip_suffix(".git").unwrap_or(text);
    let id = text.rsplit(['/', ':']).next()?;
    let address = text != id;
    if address && !(text.contains("gist.github.com") || text.contains("api.github.com/gists")) {
        return None;
    }
    valid_id(id).then(|| id.to_ascii_lowercase())
}

/// The id of the Gist GitHub answered to its creation.
pub fn parse_created(answer: &str) -> Result<String, String> {
    let gist: Value = serde_json::from_str(answer).map_err(|e| e.to_string())?;
    gist.get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_id(id))
        .map(str::to_string)
        .ok_or_else(|| tr!("gist_bad_answer").to_string())
}

/// A file of a Gist, as `gists/<id>` gives it: its text, or where to read it when it is too
/// long to be in the answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GistFile {
    pub content: Option<String>,
    pub truncated: bool,
    pub raw_url: Option<String>,
}

/// The files of a Gist, by name.
pub fn parse_files(answer: &str) -> Result<BTreeMap<String, GistFile>, String> {
    let gist: Value = serde_json::from_str(answer).map_err(|e| e.to_string())?;
    let files = gist
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| tr!("gist_bad_answer").to_string())?;
    Ok(files
        .iter()
        .map(|(name, file)| {
            let text = |key: &str| file.get(key).and_then(Value::as_str).map(str::to_string);
            let file = GistFile {
                content: text("content"),
                truncated: file
                    .get("truncated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                raw_url: text("raw_url"),
            };
            (name.clone(), file)
        })
        .collect())
}

/// What a Gist holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Remote {
    /// None when it has no `atelier-settings.json`.
    pub bundle: Option<Value>,
    /// None when it has no `atelier-sync.json`.
    pub meta: Option<Meta>,
}

/// The whole text of a file of a Gist: a truncated one is read at its raw address.
fn file_text(runner: &dyn Runner, file: &GistFile) -> Result<Option<String>, String> {
    match (&file.content, file.truncated, &file.raw_url) {
        (_, true, Some(url)) if url.starts_with("https://gist.githubusercontent.com/") => {
            runner.run(&["api", url], None).map(Some).map_err(failed)
        }
        (content, _, _) => Ok(content.clone()),
    }
}

/// Reads the Gist `id`.
pub fn read_remote(runner: &dyn Runner, id: &str) -> Result<Remote, String> {
    let endpoint = format!("gists/{id}");
    let answer = runner.run(&["api", &endpoint], None).map_err(failed)?;
    let files = parse_files(&answer)?;
    let bundle = match files.get(portable::FILE) {
        Some(file) => match file_text(runner, file)? {
            Some(text) => Some(
                serde_json::from_str::<Value>(&text)
                    .map_err(|_| tr!("not_a_settings_file").to_string())?,
            ),
            None => None,
        },
        None => None,
    };
    let meta = match files.get(SYNC_FILE) {
        Some(file) => file_text(runner, file)?.and_then(|text| serde_json::from_str(&text).ok()),
        None => None,
    };
    Ok(Remote { bundle, meta })
}

/// Writes the bundle in the Gist `id`, or in a new secret Gist. Returns the id of the Gist.
pub fn write_remote(
    runner: &dyn Runner,
    id: Option<&str>,
    bundle: &str,
    meta: &Meta,
) -> Result<String, String> {
    match id {
        Some(id) => {
            let endpoint = format!("gists/{id}");
            let body = update_body(bundle, meta).to_string();
            runner
                .run(
                    &["api", &endpoint, "-X", "PATCH", "--input", "-"],
                    Some(&body),
                )
                .map_err(failed)?;
            Ok(id.to_string())
        }
        None => {
            let body = create_body(bundle, meta).to_string();
            let answer = runner
                .run(&["api", "gists", "-X", "POST", "--input", "-"], Some(&body))
                .map_err(failed)?;
            parse_created(&answer)
        }
    }
}

/// Whether the bundle of the Gist is to be taken: written by another machine after what this
/// one last took or wrote. Between two writes, the newest wins.
pub fn should_pull(remote: &Meta, machine: &str, last: u64) -> bool {
    remote.machine != machine && remote.updated > last
}

/// A Gist of the account that looks like the one of the settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub id: String,
    /// When it last changed, as GitHub says it (`2026-12-01T10:00:00Z`).
    pub updated_at: String,
}

/// The Gists of a page of `gists` that have the description of the settings, the newest first.
pub fn parse_candidates(answer: &str) -> Vec<Candidate> {
    let list: Value = serde_json::from_str(answer).unwrap_or_default();
    let mut found: Vec<Candidate> = (list.as_array().into_iter().flatten())
        .filter(|gist| gist.get("description").and_then(Value::as_str) == Some(DESCRIPTION))
        .filter_map(|gist| {
            let id = gist.get("id").and_then(Value::as_str)?;
            valid_id(id).then(|| Candidate {
                id: id.to_string(),
                updated_at: (gist.get("updated_at").and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect();
    found.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    found
}

/// The Gists of the account that look like the one of the settings, in its last 200 Gists.
pub fn find(runner: &dyn Runner) -> Result<Vec<Candidate>, String> {
    const PER_PAGE: usize = 100;
    let mut found = Vec::new();
    for page in 1..=2 {
        let endpoint = format!("gists?per_page={PER_PAGE}&page={page}");
        let answer = runner.run(&["api", &endpoint], None).map_err(failed)?;
        let count = serde_json::from_str::<Value>(&answer)
            .ok()
            .and_then(|list| list.as_array().map(Vec::len))
            .unwrap_or(0);
        found.extend(parse_candidates(&answer));
        if count < PER_PAGE {
            break;
        }
    }
    found.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(found)
}

/// The name of a backup of the settings made at `time` (milliseconds since 1970).
pub fn backup_name(time: u64) -> String {
    format!("{BACKUP_PREFIX}{time}.json")
}

fn backup_time(name: &str) -> Option<u64> {
    name.strip_prefix(BACKUP_PREFIX)?
        .strip_suffix(".json")?
        .parse()
        .ok()
}

/// The backups among `names` that go, so that the `keep` newest stay.
pub fn backups_to_remove(names: &[String], keep: usize) -> Vec<String> {
    let mut backups: Vec<(u64, &String)> = names
        .iter()
        .filter_map(|name| Some((backup_time(name)?, name)))
        .collect();
    backups.sort_by_key(|b| std::cmp::Reverse(b.0));
    backups
        .into_iter()
        .skip(keep)
        .map(|(_, name)| name.clone())
        .collect()
}

/// Keeps `bundle` in `dir` as the backup of `time`, and removes the older ones beyond
/// `KEEP_BACKUPS`.
pub fn write_backup(dir: &Path, bundle: &Value, time: u64) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(backup_name(time));
    fs::write(&path, serde_json::to_string_pretty(bundle)?)?;
    let names: Vec<String> = fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    for name in backups_to_remove(&names, KEEP_BACKUPS) {
        let _ = fs::remove_file(dir.join(name));
    }
    Ok(path)
}

/// The hash of a bundle, to tell whether it changed.
pub fn hash(bundle: &Value) -> String {
    Sha256::digest(bundle.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A random name for this machine: nothing of the machine is in it.
pub fn new_machine_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|i| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u128(now_ns());
            hasher.write_u32(std::process::id());
            hasher.write_u8(i);
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

pub fn now_ms() -> u64 {
    u64::try_from(now_ns() / 1_000_000).unwrap_or(u64::MAX)
}

/// The page of a Gist on github.com.
pub fn page(id: &str) -> String {
    format!("https://gist.github.com/{id}")
}

/// Why the Gist is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fetch {
    /// At the start of the IDE: taken when newer, else this machine writes its changes.
    Start,
    /// Sync now: taken when newer, else written.
    SyncNow,
    /// Pull: taken whatever its time.
    Pull,
    /// A Gist the user chose: taken.
    Connect,
}

/// What a job on GitHub did.
pub enum Done {
    Pushed {
        id: String,
        updated: u64,
        hash: String,
    },
    Fetched {
        id: String,
        remote: Remote,
        why: Fetch,
    },
    Found(Vec<Candidate>),
}

/// What comes back from the thread of a job: the account, and what the job did.
pub struct Outcome {
    account: Account,
    done: Result<Done, String>,
    /// Started by the IDE and not by a button.
    automatic: bool,
}

/// The Gist sync of a window: its jobs, and what the Sync page shows.
pub struct Gist {
    runner: Arc<dyn Runner>,
    pub(super) account: Option<Account>,
    checking: Option<JoinHandle<Account>>,
    job: Option<JoinHandle<Outcome>>,
    /// When the changes of the settings are to be written.
    push_at: Option<Instant>,
    /// What the last job did, and whether it failed.
    pub(super) message: Option<(String, bool)>,
    pub(super) candidates: Option<Vec<Candidate>>,
    finding: bool,
    /// What the user pastes in "Use an existing Gist".
    pub(super) paste: String,
    /// The Folder choice of the Sync page, before a folder is chosen.
    pub(super) folder_chosen: bool,
}

impl Default for Gist {
    fn default() -> Self {
        Self {
            runner: Arc::new(Gh),
            account: None,
            checking: None,
            job: None,
            push_at: None,
            message: None,
            candidates: None,
            finding: false,
            paste: String::new(),
            folder_chosen: false,
        }
    }
}

impl Gist {
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn checking(&self) -> bool {
        self.checking.is_some()
    }
}

/// What an account that is not signed in says, for the page and the notifications.
pub fn account_problem(account: &Account) -> Option<String> {
    match account {
        Account::NoCli => Some(tr!("gist_no_gh").to_string()),
        Account::SignedOut(_) => Some(tr!("gist_signed_out").to_string()),
        Account::SignedIn(_) => None,
    }
}

impl Ide {
    fn gist_state(&mut self) -> &mut State {
        let state = &mut self.settings.gist_sync;
        if state.machine.is_empty() {
            state.machine = new_machine_id();
        }
        state
    }

    /// Runs `job` on a thread once `gh` said who is signed in; false while another job runs.
    fn gist_spawn(
        &mut self,
        ctx: &egui::Context,
        automatic: bool,
        job: impl FnOnce(&dyn Runner) -> Result<Done, String> + Send + 'static,
    ) -> bool {
        if self.gist.job.is_some() {
            return false;
        }
        let runner = self.gist.runner.clone();
        let ctx = ctx.clone();
        self.gist.job = Some(thread::spawn(move || {
            let account = account(runner.as_ref());
            let done = match account_problem(&account) {
                Some(problem) => Err(problem),
                None => job(runner.as_ref()),
            };
            ctx.request_repaint();
            Outcome {
                account,
                done,
                automatic,
            }
        }));
        true
    }

    /// Asks `gh` again who is signed in.
    pub(super) fn gist_check_account(&mut self, ctx: &egui::Context) {
        if self.gist.checking.is_some() {
            return;
        }
        let runner = self.gist.runner.clone();
        let ctx = ctx.clone();
        self.gist.checking = Some(thread::spawn(move || {
            let account = account(runner.as_ref());
            ctx.request_repaint();
            account
        }));
    }

    /// At the start: the Gist is read, and taken when it is newer.
    pub(super) fn gist_start(&mut self, ctx: &egui::Context) {
        let state = self.gist_state().clone();
        if let (true, Some(id)) = (state.on, state.id) {
            self.gist_fetch(ctx, id, Fetch::Start);
        }
    }

    fn gist_fetch(&mut self, ctx: &egui::Context, id: String, why: Fetch) {
        let automatic = why == Fetch::Start;
        self.gist_spawn(ctx, automatic, move |runner| {
            let remote = read_remote(runner, &id)?;
            Ok(Done::Fetched { id, remote, why })
        });
    }

    /// The settings changed: they are written to the Gist after `DEBOUNCE`, with the changes
    /// that come meanwhile.
    pub(super) fn gist_changed(&mut self) {
        let state = &self.settings.gist_sync;
        if state.on && state.id.is_some() {
            self.gist.push_at = Some(Instant::now() + DEBOUNCE);
        }
    }

    /// Writes the bundle of this machine to the Gist, creating it when there is none. Unless
    /// `force`, an unchanged bundle is not written.
    pub(super) fn gist_push(&mut self, ctx: &egui::Context, force: bool, automatic: bool) {
        let state = self.gist_state().clone();
        if !state.on {
            self.gist.push_at = None;
            return;
        }
        let bundle = self.settings_bundle();
        let hash = hash(&bundle);
        if !force && state.id.is_some() && hash == state.hash {
            self.gist.push_at = None;
            return;
        }
        let Ok(text) = serde_json::to_string_pretty(&bundle) else {
            return;
        };
        let meta = Meta {
            updated: now_ms(),
            machine: state.machine.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        };
        let id = state.id.clone();
        if self.gist_spawn(ctx, automatic, move |runner| {
            let id = write_remote(runner, id.as_deref(), &text, &meta)?;
            Ok(Done::Pushed {
                id,
                updated: meta.updated,
                hash,
            })
        }) {
            self.gist.push_at = None;
        }
    }

    /// Sync now: the Gist is taken when newer, else this machine writes it.
    pub(super) fn gist_sync_now(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.gist_state().id.clone() {
            self.gist_fetch(ctx, id, Fetch::SyncNow);
        }
    }

    /// Takes the bundle of the Gist, whatever its time.
    pub(super) fn gist_pull(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.gist_state().id.clone() {
            self.gist_fetch(ctx, id, Fetch::Pull);
        }
    }

    /// Connects this machine to a Gist the user pasted, and takes its settings.
    pub(super) fn gist_use(&mut self, ctx: &egui::Context, input: &str) {
        match parse_gist_ref(input) {
            Some(id) => {
                self.gist.paste.clear();
                self.gist_fetch(ctx, id, Fetch::Connect);
            }
            None => self.gist.message = Some((tr!("gist_bad_id").to_string(), true)),
        }
    }

    /// Looks for a Gist of the settings in the account.
    pub(super) fn gist_find(&mut self, ctx: &egui::Context) {
        if self.gist.finding || self.gist.job.is_some() {
            return;
        }
        self.gist.finding = true;
        self.gist_spawn(ctx, true, |runner| find(runner).map(Done::Found));
    }

    /// Forgets the Gist; it stays on GitHub.
    pub(super) fn gist_disconnect(&mut self) {
        let state = self.gist_state();
        state.id = None;
        state.last = 0;
        state.hash.clear();
        self.gist.push_at = None;
        self.gist.candidates = None;
        self.gist.finding = false;
        self.gist.message = None;
        let _ = self.persist_settings();
    }

    /// What ended since the last frame, and the changes that are due.
    pub(super) fn gist_poll(&mut self, ctx: &egui::Context) {
        if self
            .gist
            .checking
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            self.gist.account = self.gist.checking.take().and_then(|job| job.join().ok());
        }
        if self.gist.job.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(outcome) = self.gist.job.take().and_then(|job| job.join().ok())
        {
            self.gist_done(outcome, ctx);
        }
        if let Some(at) = self.gist.push_at {
            let now = Instant::now();
            if now >= at {
                if self.gist.job.is_none() {
                    self.gist_push(ctx, false, true);
                }
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
    }

    fn gist_done(&mut self, outcome: Outcome, ctx: &egui::Context) {
        self.gist.account = Some(outcome.account);
        let done = match outcome.done {
            Ok(done) => done,
            Err(error) => {
                if std::mem::take(&mut self.gist.finding) {
                    // Not looked for again at each frame.
                    self.gist.candidates = Some(Vec::new());
                }
                if outcome.automatic {
                    self.status = trf!(
                        "error_detail",
                        e = format!("{} – {error}", tr!("settings_sync"))
                    );
                }
                self.gist.message = Some((error, true));
                return;
            }
        };
        match done {
            Done::Pushed { id, updated, hash } => {
                let state = self.gist_state();
                state.id = Some(id);
                state.last = updated;
                state.hash = hash;
                self.gist.message = Some((tr!("gist_pushed").to_string(), false));
                let _ = self.persist_settings();
            }
            Done::Found(found) => {
                self.gist.finding = false;
                self.gist.candidates = Some(found);
            }
            Done::Fetched { id, remote, why } => self.gist_fetched(ctx, id, remote, why),
        }
    }

    fn gist_fetched(&mut self, ctx: &egui::Context, id: String, remote: Remote, why: Fetch) {
        let state = self.gist_state().clone();
        let Some(bundle) = remote.bundle else {
            match why {
                Fetch::Pull | Fetch::Connect => {
                    self.gist.message = Some((tr!("gist_empty").to_string(), true));
                }
                // An empty Gist takes the settings of this machine.
                Fetch::Start | Fetch::SyncNow => self.gist_push(ctx, true, why == Fetch::Start),
            }
            return;
        };
        let newer = remote
            .meta
            .as_ref()
            .is_some_and(|meta| should_pull(meta, &state.machine, state.last));
        let take = match why {
            Fetch::Pull | Fetch::Connect => true,
            Fetch::Start | Fetch::SyncNow => newer,
        };
        if !take {
            // Nothing newer there: this machine writes what changed since.
            self.gist_push(ctx, why == Fetch::SyncNow, why == Fetch::Start);
            if why == Fetch::SyncNow && self.gist.job.is_none() {
                self.gist.message = Some((tr!("gist_up_to_date").to_string(), false));
            }
            return;
        }
        let updated = remote.meta.map_or_else(now_ms, |meta| meta.updated);
        let ours = self.settings_bundle();
        let mut backup = None;
        if hash(&ours) != hash(&bundle) {
            match write_backup(&crate::cli::data_dir(), &ours, now_ms()) {
                Ok(path) => backup = Some(path),
                Err(e) => {
                    // Not taken without a way back.
                    self.gist.message = Some((trf!("error_detail", e = e), true));
                    return;
                }
            }
            if let Err(e) = self.import_settings_bundle(&bundle, ctx) {
                self.gist.message = Some((format!("{e:#}"), true));
                return;
            }
        }
        let hash = hash(&self.settings_bundle());
        let state = self.gist_state();
        state.id = Some(id);
        state.last = updated;
        state.hash = hash;
        let _ = self.persist_settings();
        self.gist.push_at = None;
        self.gist.candidates = None;
        match backup {
            Some(path) => {
                self.gist.message = Some((tr!("gist_pulled").to_string(), false));
                self.push_note_action(
                    tr!("settings_sync"),
                    tr!("gist_pulled").to_string(),
                    super::NoteAction::RestoreSettings(path),
                );
            }
            None => self.gist.message = Some((tr!("gist_up_to_date").to_string(), false)),
        }
    }

    /// Undo of a bundle taken from the Gist: the settings of before come back, and are written
    /// to the Gist in their turn.
    pub(super) fn gist_undo(&mut self, backup: &Path, ctx: &egui::Context) {
        match self.import_settings_from(backup, ctx) {
            Ok(_) => {
                self.status = tr!("gist_restored").to_string();
                self.gist_changed();
            }
            Err(e) => self.status = trf!("error_detail", e = format!("{e:#}")),
        }
    }
}

#[cfg(test)]
#[path = "../../test/app/gist_sync/tests.rs"]
mod tests;
