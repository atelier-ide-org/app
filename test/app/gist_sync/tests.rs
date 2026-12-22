use super::*;
use std::sync::Mutex;

/// A `gh` that answers from a table, and keeps what it was asked.
#[derive(Default)]
struct Fake {
    answers: Vec<(String, Result<String, RunError>)>,
    asked: Mutex<Vec<(Vec<String>, Option<String>)>>,
}

impl Fake {
    fn answer(mut self, args: &str, answer: Result<&str, RunError>) -> Self {
        self.answers
            .push((args.to_string(), answer.map(str::to_string)));
        self
    }

    fn asked(&self) -> Vec<(Vec<String>, Option<String>)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Runner for Fake {
    fn run(&self, args: &[&str], input: Option<&str>) -> Result<String, RunError> {
        self.asked.lock().unwrap().push((
            args.iter().map(|a| a.to_string()).collect(),
            input.map(str::to_string),
        ));
        let joined = args.join(" ");
        self.answers
            .iter()
            .find(|(asked, _)| *asked == joined)
            .map(|(_, answer)| answer.clone())
            .unwrap_or_else(|| Err(RunError::Failed(format!("unexpected: {joined}"))))
    }
}

fn meta(updated: u64, machine: &str) -> Meta {
    Meta {
        updated,
        machine: machine.into(),
        version: "1.2.3".into(),
    }
}

#[test]
fn the_gist_is_created_secret_with_the_bundle_and_when_it_was_written() {
    let body = create_body("{\"atelier_settings\":1}", &meta(42, "m1"));
    assert_eq!(body["public"], false);
    assert_eq!(body["description"], "Atelier IDE settings");
    assert_eq!(
        body["files"]["atelier-settings.json"]["content"],
        "{\"atelier_settings\":1}"
    );
    let sync: Value = serde_json::from_str(
        body["files"]["atelier-sync.json"]["content"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        sync,
        json!({"updated": 42, "machine": "m1", "version": "1.2.3"})
    );
    // An update never changes whether it is public.
    assert!(update_body("{}", &meta(1, "m")).get("public").is_none());
}

#[test]
fn writing_creates_the_gist_then_updates_it() {
    let fake = Fake::default()
        .answer(
            "api gists -X POST --input -",
            Ok(r#"{"id": "aa11bb22cc33dd44", "public": false}"#),
        )
        .answer("api gists/aa11bb22cc33dd44 -X PATCH --input -", Ok("{}"));
    let id = write_remote(&fake, None, "{}", &meta(1, "m")).unwrap();
    assert_eq!(id, "aa11bb22cc33dd44");
    assert_eq!(
        write_remote(&fake, Some(&id), "{}", &meta(2, "m")).unwrap(),
        id
    );
    let asked = fake.asked();
    let created: Value = serde_json::from_str(asked[0].1.as_deref().unwrap()).unwrap();
    assert_eq!(created["public"], false);
    let updated: Value = serde_json::from_str(asked[1].1.as_deref().unwrap()).unwrap();
    assert!(
        updated["files"]["atelier-sync.json"]["content"]
            .as_str()
            .unwrap()
            .contains("\"updated\": 2")
    );
}

#[test]
fn a_creation_without_an_id_is_an_error() {
    assert!(parse_created(r#"{"message": "Bad credentials"}"#).is_err());
    assert!(parse_created("not json").is_err());
    assert!(parse_created(r#"{"id": "../../user"}"#).is_err());
}

#[test]
fn the_gist_is_read_with_its_two_files() {
    let answer = json!({
        "id": "abcdef123456",
        "files": {
            "atelier-settings.json": {"content": "{\"atelier_settings\": 1, \"settings\": {\"theme\": 2}}", "truncated": false},
            "atelier-sync.json": {"content": "{\"updated\": 7, \"machine\": \"other\", \"version\": \"0.1\"}"},
        }
    })
    .to_string();
    let fake = Fake::default().answer("api gists/abcdef123456", Ok(&answer));
    let remote = read_remote(&fake, "abcdef123456").unwrap();
    assert_eq!(remote.bundle.unwrap()["settings"]["theme"], 2);
    assert_eq!(remote.meta.unwrap().updated, 7);
}

#[test]
fn a_truncated_file_is_read_at_its_raw_address() {
    let raw = "https://gist.githubusercontent.com/me/abcdef123456/raw/x/atelier-settings.json";
    let answer = json!({
        "files": {
            "atelier-settings.json": {"content": "{\"atelier_se", "truncated": true, "raw_url": raw},
        }
    })
    .to_string();
    let fake = Fake::default()
        .answer("api gists/abcdef123456", Ok(&answer))
        .answer(&format!("api {raw}"), Ok("{\"atelier_settings\": 1}"));
    let remote = read_remote(&fake, "abcdef123456").unwrap();
    assert_eq!(remote.bundle.unwrap()["atelier_settings"], 1);
    assert!(remote.meta.is_none());
    // Somewhere else than the raw files of the Gists is not asked.
    let elsewhere = GistFile {
        content: Some("cut".into()),
        truncated: true,
        raw_url: Some("https://example.com/steal".into()),
    };
    assert_eq!(
        file_text(&Fake::default(), &elsewhere).unwrap().as_deref(),
        Some("cut")
    );
}

#[test]
fn an_empty_gist_has_no_bundle_and_a_wrong_one_is_refused() {
    let fake = Fake::default()
        .answer("api gists/abcdef123456", Ok(r#"{"files": {}}"#))
        .answer(
            "api gists/abcdef654321",
            Ok(r#"{"files": {"atelier-settings.json": {"content": "not json"}}}"#),
        )
        .answer(
            "api gists/aaaaaa000000",
            Err(RunError::Failed("gh: Not Found (HTTP 404)".into())),
        );
    assert_eq!(
        read_remote(&fake, "abcdef123456").unwrap(),
        Remote::default()
    );
    assert!(read_remote(&fake, "abcdef654321").is_err());
    assert_eq!(
        read_remote(&fake, "aaaaaa000000").unwrap_err(),
        "gh: Not Found (HTTP 404)"
    );
}

#[test]
fn the_account_of_gh() {
    let signed_in = Fake::default().answer("api user --jq .login", Ok("octocat\n"));
    assert_eq!(account(&signed_in), Account::SignedIn("octocat".into()));
    let signed_out = Fake::default().answer(
        "api user --jq .login",
        Err(RunError::Failed("gh auth login".into())),
    );
    assert!(matches!(account(&signed_out), Account::SignedOut(_)));
    let missing = Fake::default().answer("api user --jq .login", Err(RunError::Missing));
    assert_eq!(account(&missing), Account::NoCli);
    assert!(account_problem(&Account::NoCli).is_some());
    assert!(account_problem(&Account::SignedIn("x".into())).is_none());
}

#[test]
fn the_gist_of_another_machine_is_taken_when_newer() {
    assert!(should_pull(&meta(200, "other"), "me", 100));
    assert!(!should_pull(&meta(100, "other"), "me", 100), "the same");
    assert!(!should_pull(&meta(50, "other"), "me", 100), "older");
    assert!(
        !should_pull(&meta(200, "me"), "me", 100),
        "written by this machine"
    );
    assert!(should_pull(&meta(1, "other"), "me", 0), "never synced");
}

#[test]
fn a_gist_is_found_by_its_id_or_its_address() {
    let id = "0123456789abcdef0123456789abcdef";
    for input in [
        id.to_string(),
        format!("  {id}  "),
        format!("https://gist.github.com/octocat/{id}"),
        format!("https://gist.github.com/octocat/{id}/"),
        format!("https://gist.github.com/{id}#file-atelier-settings-json"),
        format!("https://gist.github.com/{id}.git"),
        format!("git@gist.github.com:{id}.git"),
        format!("https://api.github.com/gists/{id}"),
        id.to_uppercase(),
    ] {
        assert_eq!(parse_gist_ref(&input).as_deref(), Some(id), "{input}");
    }
    for input in [
        "",
        "abc",
        "not an id",
        "https://github.com/octocat/0123456789abcdef",
        "gists/../user",
        "0123456789abcdefg",
    ] {
        assert_eq!(parse_gist_ref(input), None, "{input}");
    }
}

#[test]
fn the_gists_of_the_settings_are_found_in_the_account() {
    let page = json!([
        {"id": "111111aaaaaa", "description": "Atelier IDE settings", "updated_at": "2026-01-01T00:00:00Z"},
        {"id": "222222bbbbbb", "description": "notes", "updated_at": "2026-06-01T00:00:00Z"},
        {"id": "333333cccccc", "description": "Atelier IDE settings", "updated_at": "2026-03-01T00:00:00Z"},
        {"id": "../evil", "description": "Atelier IDE settings"},
    ])
    .to_string();
    let fake = Fake::default().answer("api gists?per_page=100&page=1", Ok(&page));
    let found = find(&fake).unwrap();
    assert_eq!(
        found.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["333333cccccc", "111111aaaaaa"]
    );
    // A short first page: no second one is asked.
    assert_eq!(fake.asked().len(), 1);
}

#[test]
fn a_full_first_page_asks_for_the_second_and_no_more() {
    let full: Vec<Value> = (0..100)
        .map(|i| json!({"id": format!("{i:012x}"), "description": "x"}))
        .collect();
    let full = Value::Array(full).to_string();
    let fake = Fake::default()
        .answer("api gists?per_page=100&page=1", Ok(&full))
        .answer("api gists?per_page=100&page=2", Ok(&full));
    assert!(find(&fake).unwrap().is_empty());
    assert_eq!(fake.asked().len(), 2);
}

#[test]
fn the_five_newest_backups_stay() {
    let names: Vec<String> = [5, 1, 7, 3, 9, 2, 8]
        .iter()
        .map(|t| backup_name(*t))
        .chain([
            "settings.json".to_string(),
            "settings-backup-x.json".to_string(),
        ])
        .collect();
    let mut gone = backups_to_remove(&names, 5);
    gone.sort();
    assert_eq!(gone, [backup_name(1), backup_name(2)]);
    assert!(backups_to_remove(&names[..3], 5).is_empty());
}

#[test]
fn a_backup_is_written_and_the_old_ones_go() {
    let dir = std::env::temp_dir().join(format!("atelier-gist-backups-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("settings.json"), "{}").unwrap();
    for time in 1..=7 {
        write_backup(&dir, &json!({"atelier_settings": 1, "n": time}), time).unwrap();
    }
    let mut left: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    let mut expected: Vec<String> = (3..=7).map(backup_name).collect();
    expected.push("settings.json".into());
    expected.sort();
    assert_eq!(left, expected);
    let kept: Value =
        serde_json::from_str(&fs::read_to_string(dir.join(backup_name(7))).unwrap()).unwrap();
    assert_eq!(kept["n"], 7);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_machine_has_a_random_name_and_a_bundle_a_stable_hash() {
    let (a, b) = (new_machine_id(), new_machine_id());
    assert_eq!(a.len(), 32);
    assert_ne!(a, b);
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    assert!(host.is_empty() || !a.contains(&host.to_lowercase()));
    let bundle = json!({"atelier_settings": 1, "settings": {"theme": 1}});
    assert_eq!(hash(&bundle), hash(&bundle.clone()));
    assert_ne!(hash(&bundle), hash(&json!({"atelier_settings": 1})));
}

#[test]
fn the_bundle_never_carries_the_gist_the_folder_or_a_key() {
    use crate::features::ai::{ProviderKind, settings};
    let mut ai = settings::Settings::default();
    ai.add(ProviderKind::OpenAi);
    let mut draft = settings::Draft::of(&ai);
    draft
        .keys
        .0
        .insert("openai".into(), "sk-never-in-the-gist".into());
    let ide = super::super::Settings {
        ai: draft.settings.clone(),
        sync_folder: Some(PathBuf::from("/secret/folder")),
        gist_sync: State {
            on: true,
            id: Some("abcdef123456".into()),
            machine: "machine-name-0001".into(),
            last: 12,
            hash: "feed".into(),
        },
        ..Default::default()
    };
    let bundle = portable::bundle(&serde_json::to_value(&ide).unwrap(), "[]", "");
    let text = update_body(&bundle.to_string(), &meta(1, "m")).to_string();
    for secret in [
        "sk-never-in-the-gist",
        "abcdef123456",
        "machine-name-0001",
        "/secret/folder",
        "gist_sync",
        "sync_folder",
    ] {
        assert!(!text.contains(secret), "{secret} is in the Gist");
    }
}
