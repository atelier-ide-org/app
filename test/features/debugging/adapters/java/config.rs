use super::*;

fn config(command: &str, dir: &str) -> Config {
    Config {
        name: "run".into(),
        command: command.into(),
        dir: dir.into(),
    }
}

fn parsed(command: &str) -> Option<Request> {
    parse(&config(command, ""), Path::new("/work/shop"))
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

#[test]
fn words_are_split_as_the_shells_quote_them() {
    assert_eq!(
        words("& 'mvn' '-q' 'exec:java' '-Dexec.mainClass=shop.Main'"),
        Some(strings(&[
            "&",
            "mvn",
            "-q",
            "exec:java",
            "-Dexec.mainClass=shop.Main"
        ]))
    );
    assert_eq!(
        words(r#"java Main "two words" 'it''s' '' -Dname="a b""#),
        Some(strings(&[
            "java",
            "Main",
            "two words",
            "it's",
            "",
            "-Dname=a b"
        ]))
    );
    assert_eq!(words(r"'it'\''s'"), Some(strings(&["it's"])));
    assert_eq!(words("java Main | tee out.txt"), None);
    assert_eq!(words("mvn compile && java Main"), None);
    assert_eq!(words("java 'Main"), None, "a quote left open");
}

#[test]
fn a_java_command_names_its_class_its_options_and_its_arguments() {
    let request = parsed("java -Xmx1g -Dmode=dev -cp target/classes shop.Main one 'two words'")
        .expect("a Java program");
    assert_eq!(request.main, Main::Class("shop.Main".into()));
    assert_eq!(request.cwd, Path::new("/work/shop"));
    assert_eq!(request.args, strings(&["one", "two words"]));
    assert_eq!(request.vm_args, strings(&["-Xmx1g", "-Dmode=dev"]));
    assert_eq!(
        request.class_paths,
        vec![Path::new("/work/shop").join("target/classes")]
    );
}

#[test]
fn a_java_command_may_run_a_source_file_or_a_module() {
    let file = parsed("java --enable-preview Main.java first").expect("a source file");
    assert_eq!(
        file.main,
        Main::File(Path::new("/work/shop").join("Main.java"))
    );
    assert_eq!(file.vm_args, strings(&["--enable-preview"]));
    assert_eq!(file.args, strings(&["first"]));

    let module = parsed("java -p mods -m shop/shop.Main").expect("a module");
    assert_eq!(module.main, Main::Class("shop/shop.Main".into()));
    assert_eq!(module.vm_args, strings(&["-p", "mods"]));
}

#[test]
fn the_folder_of_the_configuration_and_of_the_command_is_where_the_program_runs() {
    let root = Path::new("/work/shop");
    let inside = parse(&config("java Main", "tools"), root).unwrap();
    assert_eq!(inside.cwd, root.join("tools"));

    let posix = parsed("cd 'api' && 'mvn' '-q' 'compile' 'exec:java' '-Dexec.mainClass=api.Main'")
        .expect("what the run icon of a main types, on Linux");
    assert_eq!(posix.main, Main::Class("api.Main".into()));
    assert_eq!(posix.cwd, root.join("api"));

    let windows = parsed(
        "Set-Location -LiteralPath 'api'; & 'mvn' '-q' 'compile' 'exec:java' '-Dexec.mainClass=api.Main'",
    )
    .expect("what the run icon of a main types, on Windows");
    assert_eq!(windows.main, Main::Class("api.Main".into()));
    assert_eq!(windows.cwd, root.join("api"));
}

#[test]
fn maven_names_the_class_or_leaves_it_to_the_build() {
    let named = parsed(
        r#"./mvnw -f api/pom.xml exec:java -Dexec.mainClass=api.Main -Dexec.args="a 'b c'""#,
    )
    .expect("exec:java");
    assert_eq!(named.main, Main::Class("api.Main".into()));
    assert_eq!(named.cwd, Path::new("/work/shop").join("api"));
    assert_eq!(named.args, strings(&["a", "b c"]));

    let wrapper =
        parsed(r"& 'C:\work\shop\mvnw.cmd' '-q' 'compile' 'exec:java' '-Dexec.mainClass=Main'");
    assert_eq!(wrapper.unwrap().main, Main::Class("Main".into()));

    assert_eq!(parsed("mvn spring-boot:run").unwrap().main, Main::Only);
    assert_eq!(parsed("mvn exec:java").unwrap().main, Main::Only);
    assert_eq!(parsed("mvn clean install"), None, "nothing is run");
    assert_eq!(parsed("mvn test -Dtest=ShopTest"), None);
}

#[test]
fn gradle_runs_the_application_of_a_project() {
    let run = parsed("./gradlew run --args='--port 8080'").expect("run");
    assert_eq!(run.main, Main::Only);
    assert_eq!(run.args, strings(&["--port", "8080"]));
    assert_eq!(run.cwd, Path::new("/work/shop"));

    let module = parsed("gradle :services:api:bootRun").expect("bootRun");
    assert_eq!(module.main, Main::Only);
    assert_eq!(
        module.cwd,
        Path::new("/work/shop").join("services").join("api")
    );

    let named = parsed("gradlew.bat run -PmainClass=shop.Main").unwrap();
    assert_eq!(named.main, Main::Class("shop.Main".into()));
    assert_eq!(parsed("gradle build"), None);
    assert_eq!(parsed("gradle test --tests ShopTest"), None);
}

#[test]
fn other_commands_are_not_java_programs() {
    for command in [
        "cargo run --bin demo",
        "node server.js",
        "npm start",
        "python -u hello.py",
        "java -jar app.jar",
        "java -version",
        "java",
        "",
    ] {
        assert_eq!(parsed(command), None, "{command}");
    }
}
