use super::*;
use crate::features::services::State;

#[test]
fn containers_show_in_the_services_window() {
    let plugin = DockerPlugin {
        containers: cli::parse_lines(
            r#"{"ID":"a1","Names":"db","State":"running","Status":"Up"}
{"ID":"b2","Names":"job","State":"exited","Status":"Exited (1)"}
{"ID":"c3","Names":"new","State":"created","Status":"Created"}"#,
        ),
        ..DockerPlugin::default()
    };
    let items = plugin.services();
    let states: Vec<(&str, State)> = items.iter().map(|i| (i.label.as_str(), i.state)).collect();
    assert_eq!(
        states,
        [
            ("db", State::Running),
            ("job", State::Stopped),
            ("new", State::Idle)
        ]
    );
    assert!(
        items
            .iter()
            .all(|i| i.tool.is_some_and(|t| t.id == "docker.view"))
    );
    // Asking for them keeps them up to date.
    assert!(plugin.wanted());
}

#[test]
fn without_docker_the_services_window_says_so() {
    let plugin = DockerPlugin {
        unavailable: Some(Unavailable::Missing),
        ..DockerPlugin::default()
    };
    let items = plugin.services();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, tr!("docker.not_found"));
}

#[test]
fn the_gutter_marks_services_and_the_build() {
    let mut plugin = DockerPlugin::default();
    let compose = Path::new("/p/compose.yaml");
    let marks = plugin.run_marks(compose, "yaml", "services:\n  db:\n    image: x\n");
    assert_eq!(marks.iter().map(|m| m.line).collect::<Vec<_>>(), [0, 1]);
    let dockerfile = Path::new("/p/app/Dockerfile");
    let marks = plugin.run_marks(dockerfile, "dockerfile", "# x\nFROM alpine\n");
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].line, 1);
    assert!(
        plugin
            .run_marks(Path::new("/p/a.rs"), "rs", "fn main() {}")
            .is_empty()
    );
}

#[test]
fn the_tree_menu_offers_build_and_compose() {
    let plugin = DockerPlugin::default();
    let ids = |path: &str| -> Vec<&str> {
        plugin
            .file_commands(Path::new(path))
            .into_iter()
            .map(|c| c.id)
            .collect()
    };
    assert_eq!(ids("Dockerfile"), ["docker.build"]);
    assert_eq!(
        ids("docker-compose.yml"),
        ["docker.compose_up", "docker.compose_down"]
    );
    assert!(ids("main.rs").is_empty());
}
