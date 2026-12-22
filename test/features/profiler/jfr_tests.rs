use super::*;

const JFR: &str = r#"{"recording": {"events": [
  {"type": "jdk.ExecutionSample", "values": {"stackTrace": {"truncated": false, "frames": [
    {"method": {"type": {"name": "com.acme.Calc"}, "name": "fib"}, "lineNumber": 12},
    {"method": {"type": {"name": "com.acme.Main"}, "name": "main"}, "lineNumber": 5}
  ]}}},
  {"type": "jdk.ExecutionSample", "values": {"stackTrace": {"frames": [
    {"method": {"type": {"name": "com/acme/Main"}, "name": "main"}, "lineNumber": 6}
  ]}}},
  {"type": "jdk.ThreadPark", "values": {}}
]}}"#;

#[test]
fn the_samples_of_flight_recorder_are_stacks_of_methods() {
    let value: Value = serde_json::from_str(JFR).unwrap();
    assert!(is_jfr(&value));
    let profile = read(&value).unwrap();
    assert_eq!(profile.unit, Unit::Samples);
    assert_eq!(profile.total(), 2.0);
    let root = &profile.nodes[0];
    assert_eq!(root.children.len(), 1);
    let main = &profile.nodes[root.children[0]];
    assert_eq!(profile.frames[main.frame].name, "com.acme.Main.main");
    assert_eq!(main.total, 2.0);
    assert_eq!(main.own, 1.0);
    let fib = &profile.nodes[main.children[0]];
    assert_eq!(profile.frames[fib.frame].name, "com.acme.Calc.fib");
}
