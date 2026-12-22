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

/// A file with functions of its own, classes, nested ones, a companion and objects.
const SHOP: &str = "package com.acme

fun main() {
    val s = Shop()
    s.run { println(it) }
}

class Shop(val name: String) {
    fun buy() = 1
    inner class Cart {
        fun add() {}
    }
    companion object {
        fun create() = Shop(\"a\")
    }
    val listener = object : Runnable {
        override fun run() {}
    }
}

fun helper() = 2
data class Point(val x: Int)
fun after() = 3
object Registry {
    fun all() = listOf<Int>()
}";

#[test]
fn the_class_of_the_jvm_of_each_line_of_a_kotlin_file() {
    let classes = line_classes(SHOP, Path::new("/p/shop.kt"));
    let at = |line: usize| classes[line].as_str();
    for line in [0, 1, 3, 4, 20, 22] {
        assert_eq!(at(line), "ShopKt", "line {line}");
    }
    for line in [7, 8, 15, 16] {
        assert_eq!(at(line), "Shop", "line {line}");
    }
    assert_eq!(at(9), "Shop$Cart");
    assert_eq!(at(10), "Shop$Cart");
    assert_eq!(at(12), "Shop$Companion");
    assert_eq!(at(13), "Shop$Companion");
    assert_eq!(at(21), "Point");
    assert_eq!(at(24), "Registry");

    let named = line_classes(
        "@file:JvmName(\"Tools\")\npackage x\nfun a() = Shop::class\nfun b() = 1",
        Path::new("/p/tools.kt"),
    );
    assert_eq!(named, vec!["Tools"; 4]);
}

#[test]
fn the_java_that_gives_java_debug_the_classes_of_kotlin_breakpoints() {
    let classes = line_classes(SHOP, Path::new("/p/shop.kt"));
    let file = java_text("com.acme", &classes, &[3, 20]);
    let lines: Vec<&str> = file.split('\n').collect();
    assert_eq!(lines.len(), 21);
    assert_eq!(lines[0], "package com.acme;");
    assert_eq!(lines[3], "class ShopKt { { hashCode();");
    assert_eq!(lines[20], "} { hashCode(); } }");
    assert!(lines[4..20].iter().all(|l| l.is_empty()));

    let nested = java_text("", &classes, &[8, 10, 13]);
    let lines: Vec<&str> = nested.split('\n').collect();
    assert_eq!(lines[8], "class Shop { { hashCode();");
    assert_eq!(lines[10], "} class Cart { { hashCode();");
    assert_eq!(lines[13], "} } class Companion { { hashCode(); } } }");
    assert!(lines[0].is_empty());
    let opened = nested.matches('{').count();
    assert_eq!(opened, nested.matches('}').count());
}

#[test]
fn the_breakpoints_of_a_kotlin_file_go_to_a_java_file_by_class_of_the_top() {
    let dir = std::env::temp_dir().join(format!("atelier-kotlin-bp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shop.kt");
    std::fs::write(&file, SHOP).unwrap();
    let sources = breakpoint_sources(&file, &[13, 3, 8]).expect("written");
    let names: Vec<String> = (sources.iter())
        .map(|(path, _)| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["ShopKt.java", "Shop.java"]);
    assert_eq!(sources[0].1, vec![1]);
    assert_eq!(sources[1].1, vec![2, 0]);
    let shop = std::fs::read_to_string(&sources[1].0).unwrap();
    assert!(shop.starts_with("package com.acme;"));
    assert_eq!(
        shop.split('\n').nth(13),
        Some("} class Companion { { hashCode(); } } }")
    );
    for (path, _) in &sources {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tests_of_kotlin_wait_for_the_debugger_on_the_port_they_write() {
    assert_eq!(
        listening_port("Listening for transport dt_socket at address: 5005"),
        Some(5005)
    );
    assert_eq!(
        listening_port("Listening for transport dt_socket at address: localhost:5006"),
        Some(5006)
    );
    assert_eq!(listening_port("> Task :app:test"), None);

    let args = vec!["--console=plain".to_string(), ":app:test".into()];
    let gradle = Build::Gradle {
        top: PathBuf::from("/p"),
        project: ":app".into(),
    };
    assert_eq!(
        debug_args(&gradle, args.clone()),
        vec!["--console=plain", ":app:test", "--debug-jvm"]
    );
    let maven = Build::Maven {
        module: PathBuf::from("/p"),
    };
    assert_eq!(
        debug_args(&maven, vec!["-B".into(), "test".into()]),
        vec!["-Dmaven.surefire.debug", "-B", "test"]
    );
    assert_eq!(debug_args(&Build::Kotlinc, args.clone()), args);
}

#[test]
fn java_debug_finds_the_kotlin_files_of_the_frames_in_their_source_folders() {
    let file = Path::new("/p/app/src/test/kotlin/com/acme/ShopTest.kt");
    assert_eq!(
        source_roots(file, "com.acme", Path::new("/p/app")),
        vec![
            Path::new("/p/app/src/test/kotlin")
                .to_string_lossy()
                .into_owned()
        ]
    );
    assert!(source_roots(file, "org.other", Path::new("/p/app")).is_empty());
}
