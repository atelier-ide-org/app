use super::*;

static TOOL: ToolWindow = ToolWindow {
    id: "test.tool",
    title: crate::i18n::Text("test"),
    icon: "test",
    dock: Dock::Bottom,
    shortcut: "",
};

fn item(group: &'static str, label: &str) -> Item {
    Item {
        group,
        icon: "debug",
        label: label.into(),
        state: State::Idle,
        run: None,
        tool: Some(&TOOL),
    }
}

fn shown(rows: &[Row], items: &[Item]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            Row::Group(group, n) => format!("{group} {n}"),
            Row::Item(i) => format!("  {}", items[*i].label),
        })
        .collect()
}

#[test]
fn the_items_are_grouped_in_the_order_their_group_first_comes() {
    let items = vec![
        Item::run_configuration("build".into(), Some(State::Running)),
        item("Kubernetes", "prod"),
        Item::run_configuration("test".into(), None),
        item("Debug", "main.rs"),
        item("Kubernetes", "staging"),
    ];
    let runs = tr!("services.run_configurations");
    assert_eq!(
        shown(&rows(&items, &HashSet::new()), &items),
        [
            format!("{runs} 2"),
            "  build".into(),
            "  test".into(),
            "Kubernetes 2".into(),
            "  prod".into(),
            "  staging".into(),
            "Debug 1".into(),
            "  main.rs".into(),
        ]
    );
    let collapsed = HashSet::from(["Kubernetes".to_string(), runs.to_string()]);
    assert_eq!(
        shown(&rows(&items, &collapsed), &items),
        [
            format!("{runs} 2"),
            "Kubernetes 2".into(),
            "Debug 1".into(),
            "  main.rs".into()
        ]
    );
}

#[test]
fn a_run_configuration_is_its_own_run() {
    let config = Item::run_configuration("serve".into(), None);
    assert_eq!(config.run.as_deref(), Some("serve"));
    assert_eq!(config.state, State::Idle);
    assert!(config.tool.is_none());
    assert_eq!(State::Failed(2).icon(), Some("error"));
    assert_eq!(State::Running.icon(), None);
    assert_eq!(State::Idle.describe(), "");
}

#[test]
fn the_saved_connections_of_the_database_plugin_are_read_with_the_name_of_their_kind() {
    let text = r#"[
        { "name": "shop", "kind": "postgresql", "uri": "postgres://localhost/shop" },
        { "name": "cache", "kind": "redis", "uri": "redis://localhost" },
        { "name": "old", "uri": "mongodb://localhost" },
        { "name": "new", "kind": "cockroach", "uri": "x" }
    ]"#;
    assert_eq!(
        saved_databases(text),
        vec![
            ("shop".to_string(), "PostgreSQL"),
            ("cache".to_string(), "Redis"),
            ("old".to_string(), "MongoDB"),
            ("new".to_string(), ""),
        ]
    );
    assert!(saved_databases("").is_empty());
    assert!(saved_databases("{\"name\": \"x\"}").is_empty());
}

#[test]
fn a_saved_connection_is_listed_under_databases_and_opens_the_tool_window() {
    let item = Item::database("shop", "PostgreSQL", "database", &TOOL);
    assert_eq!(item.group, tr!("services.databases"));
    assert_eq!(item.label, "shop · PostgreSQL");
    assert_eq!(item.state, State::Idle);
    assert!(item.run.is_none());
    assert_eq!(item.tool.map(|t| t.id), Some("test.tool"));
    assert_eq!(Item::database("x", "", "database", &TOOL).label, "x");
}
