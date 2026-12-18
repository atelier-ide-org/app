use super::*;
use std::io::Cursor;

#[test]
fn a_message_written_is_read_back() {
    let message = json!({"seq": 1, "type": "request", "command": "é"});
    let mut wire = Vec::new();
    write_message(&mut wire, &message).expect("written");
    write_message(&mut wire, &json!({"seq": 2})).expect("written");
    assert!(wire.starts_with(b"Content-Length: "));
    let mut reader = Cursor::new(wire);
    assert_eq!(read_message(&mut reader).expect("read"), Some(message));
    assert_eq!(
        read_message(&mut reader).expect("read"),
        Some(json!({"seq": 2}))
    );
    assert_eq!(read_message(&mut reader).expect("read"), None);
}

#[test]
fn what_is_not_a_message_is_skipped() {
    let mut wire = b"\nrunning 1 test\nListening on port 4711\n".to_vec();
    write_message(&mut wire, &json!({"seq": 1})).expect("written");
    wire.extend(b"Content-Length: 3\r\nContent-Type: x\r\n\r\n{{{");
    write_message(&mut wire, &json!({"seq": 2})).expect("written");
    let mut reader = Cursor::new(wire);
    assert_eq!(
        read_message(&mut reader).expect("read"),
        Some(json!({"seq": 1}))
    );
    assert_eq!(
        read_message(&mut reader).expect("read"),
        Some(json!({"seq": 2}))
    );
}

#[test]
fn a_message_cut_short_is_an_error() {
    let mut reader = Cursor::new(b"Content-Length: 10\r\n\r\n{}".to_vec());
    assert!(read_message(&mut reader).is_err());
}

#[test]
fn the_reason_of_a_failure_is_the_most_precise_one() {
    let detailed = json!({
        "message": "cancelled",
        "body": {"error": {"format": "No {what} at {where}", "variables": {"what": "program", "where": "/tmp"}}},
    });
    assert_eq!(
        error_message(&detailed).as_deref(),
        Some("No program at /tmp")
    );
    let short = json!({"message": "notStopped"});
    assert_eq!(error_message(&short).as_deref(), Some("notStopped"));
    assert_eq!(error_message(&json!({"success": false})), None);
}

#[test]
fn the_output_goes_to_its_stream_and_telemetry_nowhere() {
    assert_eq!(stream(Some("stdout")), Some(Stream::Stdout));
    assert_eq!(stream(Some("stderr")), Some(Stream::Stderr));
    assert_eq!(stream(Some("console")), Some(Stream::Console));
    assert_eq!(stream(Some("important")), Some(Stream::Console));
    assert_eq!(stream(None), Some(Stream::Console));
    assert_eq!(stream(Some("telemetry")), None);
}

#[test]
fn lines_and_columns_count_from_zero_in_the_model() {
    let wire =
        json!({"id": 7, "name": "main", "line": 12, "column": 5, "source": {"path": "/a/b.rs"}});
    assert_eq!(source_path(&wire), Some("/a/b.rs"));
    let read = frame(&wire, Some(PathBuf::from("/a/b.rs")));
    assert_eq!((read.id, read.line, read.column), (7, 11, 4));
    assert_eq!(read.name, "main");
    let nowhere = frame(&json!({"id": 8, "name": "?", "line": 0}), None);
    assert_eq!((nowhere.line, nowhere.column, nowhere.path), (0, 0, None));
}

#[test]
fn a_source_the_adapter_keeps_is_not_a_file() {
    let kept = json!({"source": {"path": "<node_internals>/timers", "sourceReference": 12}});
    assert_eq!(source_path(&kept), None);
    assert_eq!(source_path(&json!({"name": "no source"})), None);
}

#[test]
fn scopes_and_variables_are_read() {
    let read = scopes(&json!({"scopes": [
        {"name": "Locals", "variablesReference": 3, "expensive": false},
        {"name": "Globals", "variablesReference": 4, "expensive": true},
    ]}));
    assert_eq!(read.len(), 2);
    assert_eq!((read[0].name.as_str(), read[0].reference), ("Locals", 3));
    assert!(read[1].expensive && !read[0].expensive);
    let read = variables(&json!({"variables": [
        {"name": "x", "value": "1", "type": "i32", "variablesReference": 0},
        {"name": "v", "value": "Vec(2)", "variablesReference": 9},
    ]}));
    assert_eq!(read[0].kind.as_deref(), Some("i32"));
    assert_eq!((read[1].kind.as_deref(), read[1].reference), (None, 9));
    assert!(variables(&json!({})).is_empty());
}

#[test]
fn the_ide_says_what_it_supports() {
    let arguments = initialize("codelldb");
    assert_eq!(arguments["clientID"], "atelier");
    assert_eq!(arguments["adapterID"], "codelldb");
    assert_eq!(arguments["pathFormat"], "path");
    for flag in [
        "linesStartAt1",
        "columnsStartAt1",
        "supportsVariableType",
        "supportsRunInTerminalRequest",
        "supportsStartDebuggingRequest",
    ] {
        assert_eq!(arguments[flag], true, "{flag}");
    }
}
