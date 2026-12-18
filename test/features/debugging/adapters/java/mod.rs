use super::*;
use crate::features::debugging::adapters::Config;

fn target(command: Option<&str>, file: Option<PathBuf>) -> Target {
    Target {
        root: PathBuf::from("/work/shop"),
        config: command.map(|command| Config {
            name: "run".into(),
            command: command.into(),
            dir: String::new(),
        }),
        file,
        line: None,
    }
}

fn written(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-debug-java-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_main_is_seen_in_its_old_and_new_forms() {
    assert!(has_main(
        "public class Main {\n    public static void main(String[] args) {}\n}"
    ));
    assert!(has_main("class Main { void main() {} }"));
    assert!(has_main("void main() {\n    IO.println(\"hi\");\n}"));
    assert!(has_main("static void\n    main (String... args) {}"));
    assert!(!has_main("class Cart { void maintain() {} }"));
    assert!(!has_main("class Cart { int main; avoid main() }"));
    assert!(!has_main("class Cart { voidmain() {} }"));
    assert!(!has_main(""));
}

#[test]
fn the_active_java_file_is_supported_when_it_has_a_main() {
    let main = written(
        "Main.java",
        "class Main { public static void main(String[] a) {} }",
    );
    let cart = written("Cart.java", "class Cart { int total() { return 0; } }");
    let script = written("main.py", "def main(): pass");
    assert!(supports(&target(None, Some(main.clone()))));
    assert!(!supports(&target(None, Some(cart))));
    assert!(!supports(&target(None, Some(script))));
    assert!(!supports(&target(
        None,
        Some(main.with_file_name("Gone.java"))
    )));
    assert!(!supports(&target(None, None)));
}

#[test]
fn a_configuration_is_supported_when_it_names_a_java_program() {
    assert!(supports(&target(
        Some("mvn exec:java -Dexec.mainClass=shop.Main"),
        None
    )));
    assert!(supports(&target(Some("java -cp out shop.Main"), None)));
    assert!(supports(&target(Some("./gradlew run"), None)));
    assert!(!supports(&target(Some("cargo run"), None)));
    assert!(!supports(&target(Some("mvn clean install"), None)));
    // The configuration is what is debugged, even with a Java file in the editor.
    let main = written(
        "Other.java",
        "class Other { static void main(String[] a) {} }",
    );
    assert!(!supports(&target(Some("npm start"), Some(main))));
}

#[test]
fn what_cannot_be_debugged_says_what_can() {
    let error = prepare(&target(Some("mvn clean install"), None), &|_| {}).unwrap_err();
    assert_eq!(error, tr!("debugging.java.unsupported_target"));
    let error = prepare(&target(None, Some("/work/shop/notes.md".into())), &|_| {}).unwrap_err();
    assert_eq!(error, tr!("debugging.java.unsupported_target"));
}

/// One side of a conversation with a debug adapter, enough to see a program stop and end.
struct Dap {
    stream: std::io::BufReader<std::net::TcpStream>,
    seq: u64,
}

impl Dap {
    fn send(&mut self, command: &str, arguments: Value) {
        use std::io::Write;
        self.seq += 1;
        let body =
            json!({"seq": self.seq, "type": "request", "command": command, "arguments": arguments})
                .to_string();
        let stream = self.stream.get_mut();
        write!(stream, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        stream.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        use std::io::{BufRead, Read};
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert_ne!(self.stream.read_line(&mut line).unwrap(), 0, "adapter gone");
            match line.trim().strip_prefix("Content-Length:") {
                Some(value) => length = value.trim().parse().unwrap(),
                None if line.trim().is_empty() => break,
                None => {}
            }
        }
        let mut body = vec![0; length];
        self.stream.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }
}

/// With the real jdtls and java-debug (a JDK 21 or later; jdtls in the folder of the IDE, or in
/// `ATELIER_LSP_DIR`; java-debug is downloaded): `cargo test -- --ignored java_debug_runs`.
#[test]
#[ignore]
fn java_debug_runs_the_demo_and_stops_on_its_breakpoint() {
    let dir = std::env::temp_dir().join(format!("atelier-java-debug-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Main.java");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/test/fixtures/demo/Main.java"),
        &file,
    )
    .unwrap();
    let target = Target {
        root: dir.clone(),
        config: None,
        file: Some(file.clone()),
        line: Some(2),
    };
    assert!(supports(&target));
    let steps = std::sync::Mutex::new(Vec::new());
    let adapter = prepare(&target, &|step| steps.lock().unwrap().push(step)).expect("an adapter");
    assert!(!steps.lock().unwrap().is_empty(), "the progress is told");
    assert_eq!(
        (adapter.id, &adapter.program, adapter.attach),
        ("java", &None, false)
    );
    assert_eq!(adapter.arguments["mainClass"], "Main");
    assert_eq!(adapter.arguments["request"], "launch");
    assert!(
        !adapter.arguments["classPaths"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let Connection::Tcp { host, port } = &adapter.connection else {
        panic!("java-debug listens on a socket");
    };

    let stream = std::net::TcpStream::connect((host.as_str(), *port)).expect("the adapter listens");
    stream
        .set_read_timeout(Some(Duration::from_secs(300)))
        .unwrap();
    let mut dap = Dap {
        stream: std::io::BufReader::new(stream),
        seq: 0,
    };
    dap.send(
        "initialize",
        json!({"clientID": "atelier", "adapterID": adapter.id, "linesStartAt1": true, "columnsStartAt1": true, "pathFormat": "path"}),
    );
    let (mut stopped, mut output, mut failed) = (Vec::new(), String::new(), Vec::new());
    loop {
        let message = dap.read();
        let name = message["event"].as_str().or(message["command"].as_str());
        if message["success"] == json!(false) {
            failed.push(message.to_string());
        }
        match (
            message["type"].as_str().unwrap_or_default(),
            name.unwrap_or_default(),
        ) {
            ("response", "initialize") => dap.send("launch", adapter.arguments.clone()),
            ("event", "initialized") => {
                // `System.out.println("Bienvenue…")`, the third line of the file.
                dap.send(
                    "setBreakpoints",
                    json!({"source": {"path": file.to_string_lossy()}, "breakpoints": [{"line": 3}]}),
                );
                dap.send("configurationDone", json!({}));
            }
            ("response", "setBreakpoints") => {
                assert_eq!(
                    message["body"]["breakpoints"][0]["verified"], true,
                    "{message}"
                );
            }
            ("event", "stopped") => {
                let thread = message["body"]["threadId"].clone();
                stopped.push(
                    message["body"]["reason"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                );
                dap.send("stackTrace", json!({"threadId": thread}));
                dap.send("continue", json!({"threadId": thread}));
            }
            ("response", "stackTrace") => {
                let frame = &message["body"]["stackFrames"][0];
                assert_eq!(frame["line"], 3, "{message}");
                assert_eq!(frame["source"]["name"], "Main.java", "{message}");
            }
            ("event", "output") if message["body"]["category"] == "stdout" => {
                output.push_str(message["body"]["output"].as_str().unwrap_or_default());
            }
            ("event", "terminated") => break,
            _ => {}
        }
        assert!(failed.is_empty(), "{failed:?}");
    }
    assert_eq!(stopped, ["breakpoint"]);
    assert!(output.contains("Bienvenue dans Atelier IDE !"), "{output}");
    assert!(output.contains("-> Rust"), "{output}");
    let _ = std::fs::remove_dir_all(&dir);
}
