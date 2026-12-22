use super::*;

const RAW: &str = "PeriodType: cpu nanoseconds
Period: 10000000
Time: 2026-12-22 10:00:00.0 +0100 CET
Duration: 1.20s
Samples:
samples/count cpu/nanoseconds
          2   20000000: 1 2 3 
                bytes:[64]
          1   10000000: 4 3 
Locations
     1: 0x4a2b3c M=1 main.fib C:/src/app/main.go:10:5 s=8
     2: 0x4a2c10 M=1 main.helper /src/app/main.go:15 s=14
             main.work /src/app/main.go:20 s=18
     3: 0x4a2d00 M=1 main.main /src/app/main.go:30 s=28
     4: 0x4a2e00 M=1 ??
Mappings
1: 0x400000/0x500000/0x0 /src/app/app  [FN]
";

#[test]
fn a_raw_profile_of_go_is_known_by_its_parts() {
    assert!(is_raw(RAW));
    assert!(!is_raw("{\"nodes\": []}"));
}

#[test]
fn the_samples_weigh_their_time_on_the_stacks_of_their_locations() {
    let profile = read(RAW).unwrap();
    assert_eq!(profile.unit, Unit::Millis);
    assert_eq!(profile.total(), 30.0);
    let names = |node: usize| profile.frames[profile.nodes[node].frame].name.clone();
    // main.main, then the function the helper is inlined in, the helper, then fib.
    let main = profile.nodes[0].children[0];
    assert_eq!(names(main), "main.main");
    assert_eq!(profile.nodes[main].total, 30.0);
    let path: Vec<String> = {
        let mut at = main;
        let mut path = vec![names(at)];
        while let Some(child) = profile.nodes[at]
            .children
            .iter()
            .copied()
            .find(|c| names(*c) != "?")
        {
            path.push(names(child));
            at = child;
        }
        path
    };
    assert_eq!(path, ["main.main", "main.work", "main.helper", "main.fib"]);
    let fib = profile
        .frames
        .iter()
        .find(|f| f.name == "main.fib")
        .unwrap();
    assert_eq!(fib.file.as_deref(), Some("C:/src/app/main.go"));
    assert_eq!(fib.line, Some(10));
    // The location without a function is kept, unnamed.
    assert!(profile.frames.iter().any(|f| f.name == "?"));
}

#[test]
fn without_the_time_of_cpu_the_last_value_counts_samples() {
    let text = "Samples:\nsamples/count\n 3: 1\nLocations\n 1: 0x1 main.main /a.go:1 s=1\n";
    let profile = read(text).unwrap();
    assert_eq!(profile.unit, Unit::Samples);
    assert_eq!(profile.total(), 3.0);
}

#[test]
fn a_function_is_its_name_its_file_and_its_line() {
    let frame = function("main.(*T).run /src/a b/t.go:7 s=3(main.(*T).run.abi0)").unwrap();
    assert_eq!(frame.name, "main.(*T).run");
    assert_eq!(frame.file.as_deref(), Some("/src/a b/t.go"));
    assert_eq!(frame.line, Some(7));
    assert!(function("??").is_none());
}
