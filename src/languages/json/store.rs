//! The schemas of SchemaStore (<https://www.schemastore.org>), as IntelliJ uses them: its catalog
//! names the schema of hundreds of JSON and YAML files by their name or their place
//! (`fileMatch`). The catalog is downloaded once and kept in the data folder of Atelier, read
//! again from there and downloaded anew once a week; the schema of a file is downloaded the
//! first time a file needs it, and kept there too. Without a network, what was kept is used,
//! and nothing else happens.
//!
//! The schemas the plugins bring come first; a schema chosen for a file (Choose JSON Schema in
//! the status bar) comes before everything.

use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

pub const CATALOG_URL: &str = "https://www.schemastore.org/api/json/catalog.json";

/// How long a downloaded catalog or schema is used before it is downloaded again.
pub const REFRESH: Duration = Duration::from_secs(7 * 24 * 3600);

/// Downloads the text at an address; given to the store so that the tests download nothing.
pub type Fetcher = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// A schema of the catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub url: String,
    /// The files it applies to: names or paths with `*`, `**` and `?`; a `!` before one excludes
    /// the files it matches.
    pub file_match: Vec<String>,
}

/// The schema of a file, as the user chose it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Choice {
    /// No schema at all.
    Nothing,
    /// The schema at this address.
    Url { name: String, url: String },
}

/// The entries of the catalog's text; the ones without a name, an address or a file are left
/// out.
pub fn parse_catalog(text: &str) -> Vec<Entry> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    value["schemas"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|s| {
                    let file_match: Vec<String> = s["fileMatch"]
                        .as_array()?
                        .iter()
                        .filter_map(|p| p.as_str().map(str::to_string))
                        .collect();
                    Some(Entry {
                        name: s["name"].as_str()?.to_string(),
                        url: s["url"].as_str()?.to_string(),
                        file_match,
                    })
                })
                .filter(|e| !e.name.is_empty() && !e.url.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether something downloaded at `fetched` is still to be used at `now`, without downloading
/// it again. A date to come (a clock set back) counts as fresh.
pub fn is_fresh(fetched: SystemTime, now: SystemTime) -> bool {
    now.duration_since(fetched)
        .map_or(true, |age| age < REFRESH)
}

/// A pattern that would take every file of a kind (`*.json`): no schema can be meant for all of
/// them.
fn too_broad(pattern: &str) -> bool {
    let pattern = pattern.trim_start_matches("**/");
    !pattern.contains('/') && pattern.starts_with("*.") && !pattern[2..].contains(['*', '.', '?'])
}

/// A name against a pattern where `*` stands for any text and `?` for one character.
fn glob_name(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    fn go(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&p[1..], &n[i..])),
            Some('?') => !n.is_empty() && go(&p[1..], &n[1..]),
            Some(c) => n.first() == Some(c) && go(&p[1..], &n[1..]),
        }
    }
    go(&p, &n)
}

/// The parts of a path against the parts of a pattern, where `**` stands for any number of
/// folders.
fn glob_parts(pattern: &[&str], names: &[&str]) -> bool {
    match pattern.first() {
        None => names.is_empty(),
        Some(&"**") => (0..=names.len()).any(|i| glob_parts(&pattern[1..], &names[i..])),
        Some(part) => {
            !names.is_empty() && glob_name(part, names[0]) && glob_parts(&pattern[1..], &names[1..])
        }
    }
}

/// Whether a file matches a pattern of `fileMatch`: a pattern without `/` is for the name of the
/// file, one with `/` for the end of its path (`.github/workflows/*.yml`).
pub fn matches(pattern: &str, path: &Path) -> bool {
    let names: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let Some(name) = names.last() else {
        return false;
    };
    let pattern = pattern.trim_start_matches("./");
    if !pattern.contains('/') {
        return glob_name(pattern, name);
    }
    let parts: Vec<&str> = pattern
        .trim_start_matches('/')
        .split('/')
        .filter(|p| !p.is_empty())
        .collect();
    // The end of the path: any folder may come before the pattern.
    (0..names.len()).any(|start| glob_parts(&parts, &names[start..]))
}

/// The entry of the catalog for a file: the first whose patterns take it and do not exclude it.
pub fn entry_for<'a>(catalog: &'a [Entry], path: &Path) -> Option<&'a Entry> {
    catalog.iter().find(|entry| {
        let mut taken = false;
        for pattern in &entry.file_match {
            if let Some(excluded) = pattern.strip_prefix('!') {
                if matches(excluded, path) {
                    return false;
                }
            } else if !too_broad(pattern) && matches(pattern, path) {
                taken = true;
            }
        }
        taken
    })
}

/// The name of the file an address is kept in.
fn cache_name(url: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    format!("{:016x}.json", hasher.finish())
}

#[derive(Default)]
struct State {
    catalog: Option<Arc<Vec<Entry>>>,
    /// The catalog was read from the disk, or its download asked, in this session.
    catalog_tried: bool,
    schemas: HashMap<String, Arc<Value>>,
    /// The addresses being downloaded, or that could not be: not asked again in this session.
    asked: HashSet<String>,
    choices: Option<HashMap<PathBuf, Choice>>,
    /// The name of the schema each file was last checked with, for the status bar.
    used: HashMap<PathBuf, String>,
}

pub struct Store {
    dir: PathBuf,
    fetcher: Fetcher,
    /// Downloads are made on the thread that asks (the tests), not in the background.
    blocking: bool,
    enabled: AtomicBool,
    /// Grows when a catalog or a schema arrives: the documents are checked again.
    generation: AtomicU64,
    state: Mutex<State>,
    repaint: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl Store {
    /// A store that keeps its downloads in `dir`.
    pub fn new(dir: PathBuf, fetcher: Fetcher) -> Self {
        Self {
            dir,
            fetcher,
            blocking: false,
            enabled: AtomicBool::new(true),
            generation: AtomicU64::new(0),
            state: Mutex::new(State::default()),
            repaint: Mutex::new(None),
        }
    }

    /// A store that downloads on the thread that asks: for the tests.
    #[cfg(test)]
    pub fn blocking(dir: PathBuf, fetcher: Fetcher) -> Self {
        Self {
            blocking: true,
            ..Self::new(dir, fetcher)
        }
    }

    pub fn set_repaint(&self, repaint: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut slot) = self.repaint.lock() {
            *slot = Some(repaint);
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        if let Some(repaint) = self.repaint.lock().ok().and_then(|r| r.clone()) {
            repaint();
        }
    }

    /// Runs a download in the background, or at once for the tests.
    fn run(self: &Arc<Self>, job: impl FnOnce(&Store) + Send + 'static) {
        if self.blocking {
            job(self);
        } else {
            let store = self.clone();
            std::thread::spawn(move || job(&store));
        }
    }

    /// Whether a kept file is fresh.
    fn fresh(file: &Path) -> bool {
        fs::metadata(file)
            .and_then(|m| m.modified())
            .is_ok_and(|at| is_fresh(at, SystemTime::now()))
    }

    /// The catalog: the one kept on the disk, downloaded again in the background when it is
    /// more than a week old or not there. None until there is one.
    pub fn catalog(self: &Arc<Self>) -> Option<Arc<Vec<Entry>>> {
        if !self.enabled() {
            return None;
        }
        let file = self.dir.join("catalog.json");
        let first = {
            let mut state = self.state.lock().ok()?;
            !std::mem::replace(&mut state.catalog_tried, true)
        };
        if first {
            if let Ok(text) = fs::read_to_string(&file) {
                let entries = parse_catalog(&text);
                if let Ok(mut state) = self.state.lock() {
                    state.catalog = Some(Arc::new(entries));
                }
            }
            if !Self::fresh(&file) {
                self.run(move |store| {
                    let Ok(text) = (store.fetcher)(CATALOG_URL) else {
                        return;
                    };
                    let entries = parse_catalog(&text);
                    if entries.is_empty() {
                        return;
                    }
                    let _ = fs::create_dir_all(&store.dir);
                    let _ = fs::write(store.dir.join("catalog.json"), &text);
                    if let Ok(mut state) = store.state.lock() {
                        state.catalog = Some(Arc::new(entries));
                    }
                    store.changed();
                });
            }
        }
        self.state.lock().ok()?.catalog.clone()
    }

    /// The schema at an address: kept in memory or on the disk, else downloaded in the
    /// background, None meanwhile. A kept schema more than a week old is downloaded again.
    pub fn schema(self: &Arc<Self>, url: &str) -> Option<Arc<Value>> {
        if !self.enabled() || !(url.starts_with("https://") || url.starts_with("http://")) {
            return None;
        }
        let url = url.trim_end_matches('#').to_string();
        if let Some(found) = self.state.lock().ok()?.schemas.get(&url) {
            return Some(found.clone());
        }
        let file = self.dir.join("schemas").join(cache_name(&url));
        let kept = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(Arc::new);
        let fresh = Self::fresh(&file);
        {
            let mut state = self.state.lock().ok()?;
            if let Some(kept) = &kept {
                state.schemas.insert(url.clone(), kept.clone());
            }
            if fresh || !state.asked.insert(url.clone()) {
                return kept;
            }
        }
        let address = url.clone();
        self.run(move |store| {
            let Ok(text) = (store.fetcher)(&address) else {
                return;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                return;
            };
            let _ = fs::create_dir_all(store.dir.join("schemas"));
            let _ = fs::write(store.dir.join("schemas").join(cache_name(&address)), &text);
            if let Ok(mut state) = store.state.lock() {
                state.schemas.insert(address, Arc::new(value));
            }
            store.changed();
        });
        self.state.lock().ok()?.schemas.get(&url).cloned()
    }

    /// The entry of the catalog for a file, when the catalog is there.
    pub fn entry_for(self: &Arc<Self>, path: &Path) -> Option<Entry> {
        let catalog = self.catalog()?;
        entry_for(&catalog, path).cloned()
    }

    fn with_choices<R>(&self, f: impl FnOnce(&mut HashMap<PathBuf, Choice>) -> R) -> Option<R> {
        let mut state = self.state.lock().ok()?;
        let choices = state.choices.get_or_insert_with(|| {
            fs::read_to_string(self.dir.join("choices.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<Vec<(PathBuf, Choice)>>(&text).ok())
                .map(|list| list.into_iter().collect())
                .unwrap_or_default()
        });
        Some(f(choices))
    }

    /// The schema chosen for a file, None for the automatic one.
    pub fn choice(&self, path: &Path) -> Option<Choice> {
        self.with_choices(|choices| choices.get(path).cloned())
            .flatten()
    }

    /// Chooses the schema of a file (None: the automatic one), kept for the next sessions.
    pub fn choose(&self, path: &Path, choice: Option<Choice>) {
        let saved = self.with_choices(|choices| {
            match choice {
                Some(choice) => choices.insert(path.to_path_buf(), choice),
                None => choices.remove(path),
            };
            let mut list: Vec<(PathBuf, Choice)> = choices
                .iter()
                .map(|(p, c)| (p.clone(), c.clone()))
                .collect();
            list.sort_by(|a, b| a.0.cmp(&b.0));
            serde_json::to_string_pretty(&list).unwrap_or_default()
        });
        if let Some(text) = saved {
            let _ = fs::create_dir_all(&self.dir);
            let _ = fs::write(self.dir.join("choices.json"), text);
        }
        self.changed();
    }

    /// Notes the schema a file was checked with, for the status bar.
    pub fn note_used(&self, path: &Path, name: Option<&str>) {
        if let Ok(mut state) = self.state.lock() {
            match name {
                Some(name) => state.used.insert(path.to_path_buf(), name.to_string()),
                None => state.used.remove(path),
            };
        }
    }

    /// The name of the schema a file was last checked with.
    pub fn used(&self, path: &Path) -> Option<String> {
        self.state.lock().ok()?.used.get(path).cloned()
    }
}

/// Downloads with the network: a minute at most, 32 MB at most.
fn download(url: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .into();
    agent
        .get(url)
        .header("User-Agent", "atelier-ide")
        .call()
        .map_err(|e| format!("{url}: {e}"))?
        .body_mut()
        .with_config()
        .limit(32 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())
}

static GLOBAL: OnceLock<Arc<Store>> = OnceLock::new();

/// The store of the IDE, in the data folder. In the tests it has nothing kept and downloads
/// nothing.
pub fn global() -> Arc<Store> {
    GLOBAL
        .get_or_init(|| {
            if cfg!(test) {
                let store = Store::new(
                    std::env::temp_dir().join(format!("atelier-no-schemas-{}", std::process::id())),
                    Arc::new(|_| Err("no network in the tests".to_string())),
                );
                store.enabled.store(false, Ordering::Relaxed);
                return Arc::new(store);
            }
            Arc::new(Store::new(
                crate::cli::data_dir().join("schemastore"),
                Arc::new(download),
            ))
        })
        .clone()
}

/// Turns the schemas of SchemaStore on or off (a setting); not in the tests.
pub fn set_enabled(on: bool) {
    if cfg!(test) {
        return;
    }
    let store = global();
    if store.enabled.swap(on, Ordering::Relaxed) != on {
        store.changed();
    }
}

#[cfg(test)]
#[path = "../../../test/languages/json/store/tests.rs"]
mod tests;
