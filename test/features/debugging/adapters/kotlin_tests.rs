use super::*;

#[test]
fn the_class_of_the_main_of_a_kotlin_file() {
    let file = Path::new("/p/src/main/kotlin/app.kt");
    assert_eq!(main_class("fun main() {}\n", file), "AppKt");
    assert_eq!(
        main_class(
            "// The app.\npackage com.acme.shop\n\nfun main() {}\n",
            file
        ),
        "com.acme.shop.AppKt"
    );
    assert_eq!(
        main_class("@file:JvmName(\"Launcher\")\npackage demo\n", file),
        "demo.Launcher"
    );
    assert_eq!(main_class("", Path::new("/p/my-tool.kt")), "My_toolKt");
}

#[test]
fn the_build_of_a_kotlin_file() {
    let root = std::env::temp_dir().join(format!("atelier-kotlin-{}", std::process::id()));
    let write = |file: &str| {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    };
    write("gradle/settings.gradle.kts");
    write("gradle/app/build.gradle.kts");
    write("gradle/app/src/main/kotlin/Main.kt");
    write("single/build.gradle");
    write("single/Main.kt");
    write("maven/pom.xml");
    write("maven/src/main/kotlin/Main.kt");
    write("alone/Main.kt");
    assert_eq!(
        build_of(&root.join("gradle/app/src/main/kotlin/Main.kt"), &root),
        Build::Gradle {
            top: root.join("gradle"),
            project: ":app".into(),
        }
    );
    assert_eq!(
        build_of(&root.join("single/Main.kt"), &root),
        Build::Gradle {
            top: root.join("single"),
            project: ":".into(),
        }
    );
    assert_eq!(
        build_of(&root.join("maven/src/main/kotlin/Main.kt"), &root),
        Build::Maven {
            module: root.join("maven")
        }
    );
    assert_eq!(build_of(&root.join("alone/Main.kt"), &root), Build::Kotlinc);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn gradle_writes_the_class_path_of_the_module() {
    let init = Path::new("/tmp/init.gradle");
    let args = gradle_args(":app", init);
    assert_eq!(args.last().unwrap(), ":app:atelierClasspath");
    assert!(args.contains(&"--no-configuration-cache".to_string()));
    assert_eq!(gradle_args(":", init).last().unwrap(), ":atelierClasspath");
    assert!(INIT_SCRIPT.contains("ATELIER_CLASSPATH="));
    let separator = if cfg!(windows) { ";" } else { ":" };
    let output =
        format!("> Task :app:compileKotlin\nATELIER_CLASSPATH=/a/classes{separator}/b/lib.jar\n");
    assert_eq!(
        written_class_path(&output),
        Some(vec![
            PathBuf::from("/a/classes"),
            PathBuf::from("/b/lib.jar")
        ])
    );
    assert_eq!(written_class_path("BUILD SUCCESSFUL"), None);
}
