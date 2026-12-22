use super::*;

/// A profile as samply saves it: one thread, `main` calling `work` (named) and a function of
/// `libfoo` that only has an address, strings shared by the threads.
const PROFILE: &str = r#"{
  "meta": {"interval": 2.0, "version": 24},
  "libs": [{"name": "libfoo.so", "debugName": "libfoo.so", "path": "/lib/libfoo.so"}],
  "shared": {"stringArray": ["main", "work", "0x1234", "src/main.rs"]},
  "threads": [{
    "name": "app", "tid": 7,
    "samples": {"length": 4, "stack": [1, 1, 2, 0], "weight": null, "weightType": "samples"},
    "stackTable": {"length": 3, "prefix": [null, 0, 0], "frame": [0, 1, 2]},
    "frameTable": {"length": 3, "func": [0, 1, 2], "address": [-1, -1, 4660], "line": [3, 10, null]},
    "funcTable": {"length": 3, "name": [0, 1, 2], "resource": [-1, -1, 0], "fileName": [3, 3, null], "lineNumber": [1, 9, null]},
    "resourceTable": {"length": 1, "lib": [0], "name": [2]}
  }]
}"#;

fn names(profile: &Profile, node: usize) -> Vec<String> {
    profile.nodes[node]
        .children
        .iter()
        .map(|c| profile.frames[profile.nodes[*c].frame].name.clone())
        .collect()
}

#[test]
fn a_samply_profile_becomes_a_call_tree_weighted_by_the_interval() {
    let value: Value = serde_json::from_str(PROFILE).unwrap();
    assert!(is_gecko(&value));
    let mut profile = read(&value, None).unwrap();
    profile.sort();
    assert_eq!(profile.unit, Unit::Millis);
    // Four samples of 2 ms.
    assert_eq!(profile.total(), 8.0);
    assert_eq!(names(&profile, 0), ["main"]);
    let main = profile.nodes[0].children[0];
    assert_eq!(profile.nodes[main].own, 2.0);
    // Unnamed, the function of the library is its address.
    assert_eq!(names(&profile, main), ["work", "libfoo.so!0x1234"]);
    let work = &profile.frames[profile.nodes[profile.nodes[main].children[0]].frame];
    assert_eq!(work.file.as_deref(), Some("src/main.rs"));
    assert_eq!(work.line, Some(10));
}

#[test]
fn the_symbols_samply_wrote_name_the_addresses() {
    let symbols = Symbols::read(
        r#"{
          "string_table": ["foo::compute", "foo::other"],
          "data": [{
            "debug_name": "libfoo.so",
            "debug_id": "ABC",
            "symbol_table": [
              {"rva": 4096, "size": 1024, "symbol": 0},
              {"rva": 8192, "size": 16, "symbol": 1}
            ],
            "known_addresses": [[8200, 1]]
          }]
        }"#,
    )
    .unwrap();
    assert_eq!(symbols.lookup("libfoo.so", 0x1234), Some("foo::compute"));
    assert_eq!(symbols.lookup("libfoo.so", 8200), Some("foo::other"));
    // Past the end of the symbol, before the first one, or another library.
    assert_eq!(symbols.lookup("libfoo.so", 8192 + 16), None);
    assert_eq!(symbols.lookup("libfoo.so", 12), None);
    assert_eq!(symbols.lookup("libbar.so", 0x1234), None);
    let value: Value = serde_json::from_str(PROFILE).unwrap();
    let profile = read(&value, Some(&symbols)).unwrap();
    assert!(profile.frames.iter().any(|f| f.name == "foo::compute"));
}

#[test]
fn entries_of_symbols_as_arrays_and_names_as_strings_are_read_too() {
    let symbols = Symbols::read(
        r#"{"data": [{"debug_name": "app", "symbol_table": [[0, 100, "app::main"]]}]}"#,
    )
    .unwrap();
    assert_eq!(symbols.lookup("app", 50), Some("app::main"));
}

#[test]
fn several_threads_are_each_under_their_name() {
    let mut value: Value = serde_json::from_str(PROFILE).unwrap();
    let mut other = value["threads"][0].clone();
    other["name"] = "worker".into();
    other["tid"] = 8.into();
    value["threads"].as_array_mut().unwrap().push(other);
    let profile = read(&value, None).unwrap();
    let mut threads = names(&profile, 0);
    threads.sort();
    assert_eq!(threads, ["app (7)", "worker (8)"]);
    assert_eq!(profile.total(), 16.0);
}

#[test]
fn strings_of_the_thread_and_weights_of_the_samples_are_read() {
    let text = r#"{
      "meta": {},
      "threads": [{
        "name": "t",
        "stringArray": ["f"],
        "samples": {"stack": [0, 0], "weight": [3, 4]},
        "stackTable": {"prefix": [null], "frame": [0]},
        "frameTable": {"func": [0]},
        "funcTable": {"name": [0]}
      }]
    }"#;
    let value: Value = serde_json::from_str(text).unwrap();
    let profile = read(&value, None).unwrap();
    // Without an interval, the weights count samples.
    assert_eq!(profile.unit, Unit::Samples);
    assert_eq!(profile.total(), 7.0);
    assert_eq!(names(&profile, 0), ["f"]);
}

#[test]
fn a_gzipped_profile_is_unzipped() {
    use std::io::Write;
    let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    zip.write_all(PROFILE.as_bytes()).unwrap();
    let bytes = zip.finish().unwrap();
    let text = crate::features::profiler::text_of(&bytes).unwrap();
    assert_eq!(text, PROFILE);
    assert_eq!(crate::features::profiler::text_of(b"{}").unwrap(), "{}");
    let profile = crate::features::profiler::profile::read(&text).unwrap();
    assert_eq!(profile.total(), 8.0);
}
