use super::*;

const CPUPROFILE: &str = r#"{
  "nodes": [
    {"id": 1, "callFrame": {"functionName": "(root)", "url": "", "lineNumber": -1}, "children": [2]},
    {"id": 2, "callFrame": {"functionName": "main", "url": "file:///app/main.js", "lineNumber": 0}, "children": [3, 4]},
    {"id": 3, "callFrame": {"functionName": "work", "url": "file:///app/main.js", "lineNumber": 9}},
    {"id": 4, "callFrame": {"functionName": "", "url": "file:///app/main.js", "lineNumber": 20}}
  ],
  "startTime": 0,
  "endTime": 10000,
  "samples": [3, 3, 4, 2, 3],
  "timeDeltas": [0, 1000, 2000, 1000, 4000]
}"#;

const SPEEDSCOPE: &str = r#"{
  "$schema": "https://www.speedscope.app/file-format-schema.json",
  "shared": {"frames": [
    {"name": "main", "file": "app.py", "line": 1},
    {"name": "fib", "file": "app.py", "line": 5}
  ]},
  "profiles": [{
    "type": "sampled", "name": "MainThread", "unit": "none",
    "startValue": 0, "endValue": 4,
    "samples": [[0, 1], [0, 1, 1], [0]],
    "weights": [1, 2, 1]
  }]
}"#;

fn name(profile: &Profile, node: usize) -> &str {
    &profile.frames[profile.nodes[node].frame].name
}

#[test]
fn a_cpuprofile_gives_the_time_of_each_call_from_the_deltas() {
    let profile = read(CPUPROFILE).unwrap();
    assert_eq!(profile.unit, Unit::Millis);
    // Each sample lasts until the next one: 1 + 2 + 1 + 4 + 0 ms.
    assert!((profile.total() - 8.0).abs() < 1e-9);
    let main = profile.nodes[0].children[0];
    assert_eq!(name(&profile, main), "main");
    assert!((profile.nodes[main].own - 4.0).abs() < 1e-9);
    // The heaviest first.
    let children: Vec<&str> = profile.nodes[main]
        .children
        .iter()
        .map(|c| name(&profile, *c))
        .collect();
    assert_eq!(children, ["work", "(anonymous)"]);
    let work = &profile.frames[profile.nodes[profile.nodes[main].children[0]].frame];
    assert_eq!(work.line, Some(10));
    assert_eq!(work.file.as_deref(), Some("file:///app/main.js"));
}

#[test]
fn a_speedscope_profile_of_samples_counts_samples() {
    let profile = read(SPEEDSCOPE).unwrap();
    assert_eq!(profile.unit, Unit::Samples);
    assert_eq!(profile.total(), 4.0);
    let main = profile.nodes[0].children[0];
    assert_eq!(profile.nodes[main].own, 1.0);
    let fib = profile.nodes[main].children[0];
    assert_eq!(profile.nodes[fib].total, 3.0);
    assert_eq!(profile.nodes[fib].own, 1.0);
}

#[test]
fn a_recursive_function_counts_its_total_once_in_the_hot_list() {
    let profile = read(SPEEDSCOPE).unwrap();
    let hot = profile.hot();
    let fib = hot
        .iter()
        .find(|h| profile.frames[h.frame].name == "fib")
        .unwrap();
    assert_eq!(fib.own, 3.0);
    assert_eq!(fib.total, 3.0);
    assert_eq!(profile.frames[hot[0].frame].name, "fib");
}

#[test]
fn an_evented_speedscope_profile_counts_the_time_between_events() {
    let text = r#"{
      "shared": {"frames": [{"name": "a"}, {"name": "b"}]},
      "profiles": [{
        "type": "evented", "name": "t", "unit": "milliseconds", "startValue": 0, "endValue": 10,
        "events": [
          {"type": "O", "frame": 0, "at": 0},
          {"type": "O", "frame": 1, "at": 2},
          {"type": "C", "frame": 1, "at": 7},
          {"type": "C", "frame": 0, "at": 10}
        ]
      }]
    }"#;
    let profile = read(text).unwrap();
    assert_eq!(profile.total(), 10.0);
    let a = profile.nodes[0].children[0];
    assert_eq!(profile.nodes[a].own, 5.0);
    assert_eq!(profile.path(profile.nodes[a].children[0]).len(), 3);
}

#[test]
fn something_else_is_refused() {
    assert!(read("{}").is_err());
    assert!(read("not json").is_err());
}
