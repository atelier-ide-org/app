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
