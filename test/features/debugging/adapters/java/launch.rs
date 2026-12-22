use super::*;
use serde_json::json;

fn request(main: Main, cwd: &str) -> Request {
    Request {
        main,
        cwd: PathBuf::from(cwd),
        args: Vec::new(),
        vm_args: Vec::new(),
        class_paths: Vec::new(),
    }
}

/// What jdtls answered `vscode.java.resolveMainClass` for a Maven project of two modules.
fn project() -> Vec<MainClass> {
    main_classes(&json!([
        {"mainClass": "shop.Main", "projectName": "shop", "filePath": "/work/shop/src/main/java/shop/Main.java"},
        {"mainClass": "shop.tools.Import", "projectName": "shop", "filePath": "/work/shop/src/main/java/shop/tools/Import.java"},
        {"mainClass": "api.Main", "projectName": "api", "filePath": "/work/api/src/main/java/api/Main.java"},
    ]))
}

#[test]
fn the_answers_of_jdtls_are_read() {
    let classes = project();
    assert_eq!(classes.len(), 3);
    assert_eq!(classes[0].class, "shop.Main");
    assert_eq!(classes[0].project, "shop");
    assert_eq!(
        classes[0].file.as_deref(),
        Some(Path::new("/work/shop/src/main/java/shop/Main.java"))
    );
    assert_eq!(classes[0].line, None);

    // `vscode.java.resolveMainMethod`, as jdtls 1.65 with java-debug 0.53.1 answered.
    let methods = main_classes(&json!([{
        "range": {"start": {"line": 1, "character": 23}, "end": {"line": 1, "character": 27}},
        "mainClass": "Main",
        "projectName": "plain_f0ab2727",
    }]));
    assert_eq!(methods[0].class, "Main");
    assert_eq!(methods[0].project, "plain_f0ab2727");
    assert_eq!((methods[0].file.as_ref(), methods[0].line), (None, Some(1)));

    assert!(main_classes(&json!(null)).is_empty());
    assert!(main_classes(&json!([{"projectName": "shop"}])).is_empty());
}

#[test]
fn the_class_of_the_file_is_picked() {
    let file = Main::File("/work/shop/src/main/java/shop/tools/Import.java".into());
    let picked = pick(&project(), &request(file, "/work"), None).unwrap();
    assert_eq!(picked.class, "shop.tools.Import");
    assert_eq!(picked.project, "shop");

    let other = Main::File("/work/shop/src/main/java/shop/Cart.java".into());
    let error = pick(&project(), &request(other, "/work"), None).unwrap_err();
    assert!(!error.is_empty());
}

#[test]
fn the_caret_chooses_between_the_classes_of_a_file() {
    let methods = main_classes(&json!([
        {"range": {"start": {"line": 3, "character": 0}}, "mainClass": "demo.Tools", "projectName": "demo"},
        {"range": {"start": {"line": 20, "character": 0}}, "mainClass": "demo.Tools$Inner", "projectName": "demo"},
    ]));
    let ask = |line| {
        let file = Main::File("/work/demo/Tools.java".into());
        pick(&methods, &request(file, "/work/demo"), line)
            .unwrap()
            .class
    };
    assert_eq!(ask(Some(25)), "demo.Tools$Inner");
    assert_eq!(ask(Some(10)), "demo.Tools");
    assert_eq!(
        ask(Some(0)),
        "demo.Tools",
        "above both: the class of the file"
    );
    assert_eq!(ask(None), "demo.Tools");
}

#[test]
fn a_named_class_is_found_in_the_project_of_its_folder() {
    let named =
        |class: &str, cwd: &str| pick(&project(), &request(Main::Class(class.into()), cwd), None);
    assert_eq!(named("api.Main", "/work").unwrap().project, "api");
    assert_eq!(
        named("shop.tools.Import", "/work/shop").unwrap().project,
        "shop"
    );
    assert!(named("shop.Missing", "/work/shop").is_err());

    let twice = main_classes(&json!([
        {"mainClass": "Main", "projectName": "one", "filePath": "/work/one/Main.java"},
        {"mainClass": "Main", "projectName": "two", "filePath": "/work/two/Main.java"},
    ]));
    let second = pick(
        &twice,
        &request(Main::Class("Main".into()), "/work/two"),
        None,
    );
    assert_eq!(second.unwrap().project, "two");

    let modular = main_classes(&json!([
        {"mainClass": "shop/shop.Main", "projectName": "shop", "filePath": "/work/shop/Main.java"},
    ]));
    let plain = pick(
        &modular,
        &request(Main::Class("shop.Main".into()), "/work"),
        None,
    );
    assert_eq!(
        plain.unwrap().class,
        "shop/shop.Main",
        "the module jdtls knows"
    );
}

#[test]
fn a_build_that_does_not_name_its_class_needs_a_single_one() {
    let only = |cwd: &str| pick(&project(), &request(Main::Only, cwd), None);
    assert_eq!(only("/work/api").unwrap().class, "api.Main");
    let several = only("/work/shop").unwrap_err();
    assert!(!several.is_empty());
    assert!(pick(&[], &request(Main::Only, "/work"), None).is_err());
}

#[test]
fn paths_port_and_build_status_are_read() {
    // `vscode.java.resolveClasspath`: the module paths, then the class paths.
    let answer = json!([
        [],
        ["/work/shop/target/classes", "/home/t/.m2/gson-2.11.0.jar"]
    ]);
    let (modules, classes) = class_paths(&answer).unwrap();
    assert!(modules.is_empty());
    assert_eq!(classes.len(), 2);
    assert_eq!(class_paths(&json!([[], []])), None);
    assert_eq!(class_paths(&json!(null)), None);

    assert_eq!(port(&json!(65112)), Some(65112));
    assert_eq!(port(&json!({"port": 5005, "authToken": "t"})), Some(5005));
    assert_eq!(port(&json!(0)), None);
    assert_eq!(port(&json!(70000)), None);
    assert_eq!(port(&json!("65112")), None);

    assert!(built(&json!(1)));
    for failed in [json!(0), json!(2), json!(3), json!(null)] {
        assert!(!built(&failed), "{failed}");
    }
}

#[test]
fn arguments_are_quoted_as_java_debug_splits_them() {
    let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let plain = words(&["one", "two words", ""]);
    assert_eq!(command_line(&plain, true), r#"one "two words" """#);
    assert_eq!(command_line(&plain, false), r#"one "two words" """#);
    let paths = words(&[r"C:\data\in", r"C:\my data\", r#"say "hi""#]);
    assert_eq!(
        command_line(&paths, true),
        r#"C:\data\in "C:\my data\\" "say \"hi\"""#
    );
    let shell = words(&[r"a\b", "it's", r#"say "hi""#]);
    assert_eq!(command_line(&shell, false), r#""a\\b" "it's" "say \"hi\"""#);
    assert_eq!(command_line(&[], true), "");
}

#[test]
fn the_launch_request_is_what_java_debug_expects() {
    let main = MainClass {
        class: "shop/shop.Main".into(),
        project: "shop".into(),
        file: None,
        line: None,
    };
    let mut asked = request(Main::Class("shop.Main".into()), "/work/shop");
    asked.args = vec!["--port".into(), "8080".into()];
    asked.vm_args = vec!["-Xmx1g".into()];
    let modules = vec!["/work/shop/target/classes".to_string()];
    let classes = vec!["/home/t/.m2/gson-2.11.0.jar".to_string()];
    let arguments = arguments(&main, &asked, &modules, &classes, Some("/jdk/bin/java"));
    assert_eq!(
        arguments,
        json!({
            "type": "java",
            "name": "shop.Main",
            "request": "launch",
            "mainClass": "shop/shop.Main",
            "projectName": "shop",
            "modulePaths": ["/work/shop/target/classes"],
            "classPaths": ["/home/t/.m2/gson-2.11.0.jar"],
            "cwd": "/work/shop",
            "args": "--port 8080",
            "vmArgs": "-Xmx1g",
            "console": "internalConsole",
            "encoding": "UTF-8",
            "stopOnEntry": false,
            "shortenCommandLine": "none",
            "javaExec": "/jdk/bin/java",
        })
    );
    let without = super::arguments(&main, &asked, &[], &classes, None);
    assert!(without.get("javaExec").is_none());
}

#[test]
fn a_command_line_too_long_for_windows_is_shortened() {
    let main = MainClass {
        class: "Main".into(),
        project: "shop".into(),
        file: None,
        line: None,
    };
    let asked = request(Main::Class("Main".into()), "/work/shop");
    let classes = vec!["/work/shop/target/classes".to_string()];
    let mut short = arguments(&main, &asked, &[], &classes, None);
    shortened(&mut short, 300);
    assert_eq!(short["shortenCommandLine"], "none");
    let mut long = arguments(&main, &asked, &[], &classes, None);
    shortened(&mut long, 9000);
    assert_eq!(long["shortenCommandLine"], "jarmanifest");
    let mut modular = arguments(&main, &asked, &classes, &[], None);
    shortened(&mut modular, 9000);
    assert_eq!(modular["shortenCommandLine"], "argfile");
}

#[test]
fn java_debug_attaches_to_a_jvm_that_waits_on_a_port() {
    let arguments = attach_arguments("ShopTest.kt", 5005);
    assert_eq!(arguments["type"], "java");
    assert_eq!(arguments["request"], "attach");
    assert_eq!(arguments["hostName"], "localhost");
    assert_eq!(arguments["port"], 5005);
}
