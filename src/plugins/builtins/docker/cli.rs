//! What the Docker plugin asks the `docker` command, and how it reads its answers: the lines of
//! `--format '{{json .}}'`, one object a line, and the command lines of the actions.

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
};

/// The longest answer kept (logs, inspect): its end.
const MAX_TEXT: usize = 300_000;

/// Where to install Docker, shown when the command cannot be found.
pub const INSTALL_URL: &str = "https://docs.docker.com/get-started/get-docker/";

/// The format that gives one JSON object a line.
const JSON_LINES: &str = "{{json .}}";

/// Why `docker` could not answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unavailable {
    /// No `docker` on the PATH.
    Missing,
    /// The command is there, its daemon (Docker Desktop, dockerd) does not answer.
    DaemonDown(String),
    /// Any other failure, with its message.
    Failed(String),
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str(tr!("docker.not_found")),
            Self::DaemonDown(e) | Self::Failed(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for Unavailable {}

/// What the message of a failed command says: the daemon is not running, or something else.
pub fn classify(stderr: &str) -> Unavailable {
    let text = stderr.trim();
    let lower = text.to_lowercase();
    let down = [
        "cannot connect to the docker daemon",
        "is the docker daemon running",
        "error during connect",
        "docker daemon is not running",
        "pipe/docker_engine",
        "pipe/dockerdesktop",
    ];
    if down.iter().any(|d| lower.contains(d)) {
        Unavailable::DaemonDown(text.to_string())
    } else {
        Unavailable::Failed(text.to_string())
    }
}

/// Runs `docker` with these arguments, off the interface thread, and gives its output.
pub fn docker(args: &[String]) -> Result<String> {
    docker_in(args, None)
}

/// Runs `docker` in a folder (compose files, a build context).
pub fn docker_in(args: &[String], dir: Option<&Path>) -> Result<String> {
    let mut cmd = Process::new("docker");
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            anyhow!(Unavailable::Missing)
        } else {
            anyhow!(Unavailable::Failed(trf!("docker.cannot_start", e = e)))
        }
    })?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        bail!(classify(&err));
    }
    Ok(keep_end(
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

/// The end of a long text, at most [`MAX_TEXT`] bytes.
fn keep_end(mut text: String) -> String {
    if text.len() > MAX_TEXT {
        let mut cut = text.len() - MAX_TEXT;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text = format!("{}\n{}", tr!("docker.start_cut"), &text[cut..]);
    }
    text
}

/// The reason of a failure, when it is one of `docker` itself.
pub fn unavailable(error: &anyhow::Error) -> Option<&Unavailable> {
    error.downcast_ref::<Unavailable>()
}

pub fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

/// Reads the answer of `--format '{{json .}}'` (one object a line) or of `--format json` (an
/// array, as older `docker compose ps` print), skipping what is not an object of that kind.
pub fn parse_lines<T: DeserializeOwned>(text: &str) -> Vec<T> {
    let trimmed = text.trim();
    if trimmed.starts_with('[') {
        return serde_json::from_str::<Vec<serde_json::Value>>(trimmed)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
    }
    trimmed
        .lines()
        .filter(|l| l.trim_start().starts_with('{'))
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Container {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "Names")]
    pub names: String,
    #[serde(rename = "Image")]
    pub image: String,
    /// `running`, `exited`, `created`, `paused`, `restarting`, `dead`.
    #[serde(rename = "State")]
    pub state: String,
    /// `Up 3 minutes`, `Exited (0) 2 hours ago`.
    #[serde(rename = "Status")]
    pub status: String,
    #[serde(rename = "Ports")]
    pub ports: String,
    #[serde(rename = "Labels")]
    pub labels: String,
}

impl Container {
    pub fn running(&self) -> bool {
        matches!(self.state.as_str(), "running" | "restarting" | "paused")
    }

    /// Its name, else its short id.
    pub fn name(&self) -> &str {
        match self.names.split(',').next() {
            Some(name) if !name.is_empty() => name,
            _ => short_id(&self.id),
        }
    }

    /// The Compose project it belongs to, if any.
    pub fn compose_project(&self) -> Option<&str> {
        label(&self.labels, "com.docker.compose.project")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Image {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "Repository")]
    pub repository: String,
    #[serde(rename = "Tag")]
    pub tag: String,
    #[serde(rename = "Size")]
    pub size: String,
    #[serde(rename = "CreatedSince")]
    pub created: String,
}

impl Image {
    /// `repository:tag`, or the id of an image without a name (`<none>`).
    pub fn reference(&self) -> String {
        match (self.repository.as_str(), self.tag.as_str()) {
            ("<none>" | "", _) => short_id(&self.id).to_string(),
            (repo, "<none>" | "") => repo.to_string(),
            (repo, tag) => format!("{repo}:{tag}"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Volume {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Driver")]
    pub driver: String,
    #[serde(rename = "Mountpoint")]
    pub mountpoint: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Network {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Driver")]
    pub driver: String,
    #[serde(rename = "Scope")]
    pub scope: String,
}

impl Network {
    /// The networks Docker makes itself, which cannot be removed.
    pub fn builtin(&self) -> bool {
        matches!(self.name.as_str(), "bridge" | "host" | "none")
    }
}

/// A service of `docker compose ps`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ComposeService {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Service")]
    pub service: String,
    #[serde(rename = "State")]
    pub state: String,
    #[serde(rename = "Status")]
    pub status: String,
    #[serde(rename = "Image")]
    pub image: String,
}

/// The first 12 characters of an id, as `docker ps` prints them.
pub fn short_id(id: &str) -> &str {
    let id = id.strip_prefix("sha256:").unwrap_or(id);
    id.get(..12).unwrap_or(id)
}

/// The value of a label in the `Labels` of `docker ps` (`a=1,b=2`).
pub fn label<'a>(labels: &'a str, key: &str) -> Option<&'a str> {
    labels
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

// ---- Command lines ---------------------------------------------------------------------------

/// What the window lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Containers,
    Images,
    Volumes,
    Networks,
}

pub fn list_args(kind: Kind) -> Vec<String> {
    let mut args = match kind {
        Kind::Containers => strings(&["ps", "--all", "--no-trunc"]),
        Kind::Images => strings(&["images"]),
        Kind::Volumes => strings(&["volume", "ls"]),
        Kind::Networks => strings(&["network", "ls"]),
    };
    args.extend(["--format".into(), JSON_LINES.into()]);
    args
}

/// What can be done to a container in the background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
    /// Removes it, stopping it first if it runs.
    Remove,
}

pub fn container_args(action: ContainerAction, id: &str) -> Vec<String> {
    match action {
        ContainerAction::Start => strings(&["start", id]),
        ContainerAction::Stop => strings(&["stop", id]),
        ContainerAction::Restart => strings(&["restart", id]),
        ContainerAction::Remove => strings(&["rm", "--force", id]),
    }
}

/// The logs of a container, followed, from its last 500 lines.
pub fn logs_args(id: &str) -> Vec<String> {
    strings(&["logs", "--follow", "--tail", "500", id])
}

/// A shell in a running container: `sh`, which every image but the smallest ones has.
pub fn shell_args(id: &str) -> Vec<String> {
    strings(&["exec", "-it", id, "sh"])
}

pub fn inspect_args(id: &str) -> Vec<String> {
    strings(&["inspect", id])
}

pub fn remove_image_args(id: &str) -> Vec<String> {
    strings(&["image", "rm", id])
}

pub fn remove_volume_args(name: &str) -> Vec<String> {
    strings(&["volume", "rm", name])
}

pub fn remove_network_args(name: &str) -> Vec<String> {
    strings(&["network", "rm", name])
}

pub fn pull_args(image: &str) -> Vec<String> {
    strings(&["pull", image.trim()])
}

/// What the Run dialog of an image asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunOptions {
    pub image: String,
    /// The name of the container; empty, Docker chooses one.
    pub name: String,
    /// Published ports, separated by commas or spaces: `8080:80, 5432:5432`.
    pub ports: String,
    /// Variables, one a line or separated by commas: `KEY=value`.
    pub env: String,
}

/// Words separated by commas, spaces or new lines.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', ' ', '\n', '\r', '\t'])
        .map(str::trim)
        .filter(|w| !w.is_empty())
}

/// `docker run --detach` for the Run dialog. Variables are one a line, or separated by commas
/// on one line (a value cannot then hold a comma).
pub fn run_args(options: &RunOptions) -> Vec<String> {
    let mut args = strings(&["run", "--detach"]);
    let name = options.name.trim();
    if !name.is_empty() {
        args.extend(["--name".into(), name.into()]);
    }
    for port in words(&options.ports) {
        args.extend(["--publish".into(), port.into()]);
    }
    let env: Vec<&str> = if options.env.contains('\n') {
        options.env.lines().map(str::trim).collect()
    } else {
        options.env.split(',').map(str::trim).collect()
    };
    for var in env.into_iter().filter(|v| !v.is_empty()) {
        args.extend(["--env".into(), var.into()]);
    }
    args.push(options.image.trim().into());
    args
}

// ---- Compose and Dockerfile ------------------------------------------------------------------

/// The names Docker Compose looks for, in its order.
pub const COMPOSE_FILES: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yml",
    "docker-compose.yaml",
];

pub fn is_compose_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| COMPOSE_FILES.contains(&n.to_ascii_lowercase().as_str()))
}

/// `Dockerfile`, `Dockerfile.dev`, `Containerfile`, `app.dockerfile`.
pub fn is_dockerfile(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    name == "dockerfile"
        || name == "containerfile"
        || name.starts_with("dockerfile.")
        || name.ends_with(".dockerfile")
}

/// The compose files of the project: at its root, then in its folders one level down.
pub fn find_compose_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut in_dir = |dir: &Path| {
        if let Some(name) = COMPOSE_FILES.iter().find(|n| dir.join(n).is_file()) {
            found.push(dir.join(name));
        }
    };
    in_dir(root);
    let Ok(entries) = std::fs::read_dir(root) else {
        return found;
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !n.starts_with('.') && !crate::project::is_library(n))
        })
        .collect();
    dirs.sort();
    for dir in dirs {
        in_dir(&dir);
    }
    found
}

/// `docker compose --file <file> <args>`.
pub fn compose_args(file: &Path, args: &[&str]) -> Vec<String> {
    let mut out = strings(&["compose", "--file"]);
    out.push(file.to_string_lossy().into_owned());
    out.extend(strings(args));
    out
}

/// The services of a compose file `ps` lists, all of them, stopped ones too.
pub fn compose_ps_args(file: &Path) -> Vec<String> {
    compose_args(file, &["ps", "--all", "--format", "json"])
}

/// Starts the services of a compose file in the background; one service only when named.
pub fn compose_up_args(file: &Path, service: Option<&str>) -> Vec<String> {
    let mut args = compose_args(file, &["up", "--detach"]);
    args.extend(service.map(str::to_string));
    args
}

pub fn compose_down_args(file: &Path) -> Vec<String> {
    compose_args(file, &["down"])
}

/// The lines of a compose file that name a service (0-based), the line of `services:` first
/// with no name: the run icons of the gutter.
pub fn compose_service_lines(text: &str) -> Vec<(usize, Option<String>)> {
    let mut out = Vec::new();
    let mut in_services = false;
    let mut indent: Option<usize> = None;
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim_end();
        let content = trimmed.trim_start();
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        let depth = trimmed.len() - content.len();
        if depth == 0 {
            in_services = content.starts_with("services:");
            indent = None;
            if in_services {
                out.push((n, None));
            }
            continue;
        }
        if !in_services {
            continue;
        }
        let level = *indent.get_or_insert(depth);
        if depth != level {
            continue;
        }
        if let Some((key, _)) = content.split_once(':') {
            let key = key.trim().trim_matches(['"', '\'']);
            if !key.is_empty() && !key.starts_with('-') {
                out.push((n, Some(key.to_string())));
            }
        }
    }
    out
}

/// The name of the image a Dockerfile builds: its folder, in the characters a tag allows.
pub fn image_tag(dockerfile: &Path) -> String {
    let folder = dockerfile
        .parent()
        .and_then(|d| d.file_name())
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut tag: String = folder
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '.' | '_' | '-' => c,
            _ => '-',
        })
        .collect();
    tag = tag
        .trim_matches(|c: char| !c.is_ascii_alphanumeric())
        .to_string();
    if tag.is_empty() { "image".into() } else { tag }
}

/// `docker build --tag <tag> --file <Dockerfile> .`, run from the folder of the Dockerfile.
pub fn build_args(dockerfile: &Path, tag: &str) -> Vec<String> {
    let name = dockerfile
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Dockerfile".into());
    let mut args = strings(&["build", "--tag", tag, "--file"]);
    args.push(name);
    args.push(".".into());
    args
}

/// The line of the first `FROM` of a Dockerfile (0-based): its run icon.
pub fn first_from_line(text: &str) -> Option<usize> {
    text.lines().position(|l| {
        l.trim_start()
            .get(..5)
            .is_some_and(|w| w.eq_ignore_ascii_case("from "))
    })
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/docker/cli/tests.rs"]
mod tests;
