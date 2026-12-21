use super::*;

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

#[test]
fn the_kind_of_a_process_is_told_by_its_program() {
    assert_eq!(kind_of("node.exe"), Kind::Node);
    assert_eq!(kind_of("node"), Kind::Node);
    assert_eq!(kind_of("python3.12"), Kind::Python);
    assert_eq!(kind_of("Python.exe"), Kind::Python);
    assert_eq!(kind_of("pythonw.exe"), Kind::Python);
    assert_eq!(kind_of("demo.exe"), Kind::Native);
    assert_eq!(kind_of("nodemon"), Kind::Native);
}

#[test]
fn the_inspector_port_is_the_one_of_the_command() {
    assert_eq!(inspector_port(&words("node app.js")), 9229);
    assert_eq!(inspector_port(&words("node --inspect app.js")), 9229);
    assert_eq!(inspector_port(&words("node --inspect=9230 app.js")), 9230);
    assert_eq!(
        inspector_port(&words("node --inspect-brk=0.0.0.0:9331 a.js")),
        9331
    );
    assert_eq!(
        inspector_port(&words("node --inspect-port=9400 a.js")),
        9400
    );
    // A port chosen by the system cannot be known.
    assert_eq!(inspector_port(&words("node --inspect=0 a.js")), 9229);
}

#[test]
fn each_adapter_is_asked_to_attach() {
    let native = native_arguments("demo (12)", 12);
    assert_eq!(
        (native["request"].as_str(), native["pid"].as_u64()),
        (Some("attach"), Some(12))
    );
    let python = python_arguments("py (13)", 13);
    assert_eq!(python["processId"], 13);
    assert_eq!(python["type"], "debugpy");
    let node = node_arguments("Node.js :9230", 9230, Path::new("/p"));
    assert_eq!(
        (node["port"].as_u64(), node["request"].as_str()),
        (Some(9230), Some("attach"))
    );
    assert_eq!(node["type"], "pwa-node");
}

#[test]
fn the_title_names_what_is_attached_to() {
    let local = Local {
        pid: 7,
        name: "demo".into(),
        command: Vec::new(),
        exe: None,
        kind: Kind::Native,
    };
    assert_eq!(Attach::Process(local).title(), "demo (7)");
    assert_eq!(Attach::Inspector(9229).title(), "Node.js :9229");
}

#[test]
fn the_processes_of_the_machine_are_listed_but_this_one() {
    let all = processes();
    assert!(!all.is_empty());
    assert!(all.iter().all(|p| p.pid != std::process::id()));
}
