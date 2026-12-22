use super::*;
use std::path::PathBuf;

const POM: &str = "<project>
    <modelVersion>4.0.0</modelVersion>
    <properties>
        <maven.compiler.source>11</maven.compiler.source>
        <maven.compiler.target>11</maven.compiler.target>
    </properties>
    <dependencies>
        <!-- The tests. -->
        <dependency>
            <groupId>org.junit</groupId>
            <artifactId>junit</artifactId>
            <version>5</version>
            <scope>test</scope>
        </dependency>
    </dependencies>
    <build>
        <plugins>
            <plugin>
                <artifactId>maven-surefire-plugin</artifactId>
                <dependencies>
                    <dependency>
                        <groupId>org.x</groupId>
                        <artifactId>y</artifactId>
                    </dependency>
                </dependencies>
            </plugin>
        </plugins>
    </build>
</project>
";

#[test]
fn the_java_of_a_pom_is_changed_where_it_is_said() {
    let changed = pom_set_level(POM, "17").unwrap();
    assert_eq!(
        changed,
        POM.replace(">11<", ">17<"),
        "source and target, nothing else"
    );
    // The same level: nothing to do.
    assert_eq!(pom_set_level(&changed, "17"), None);
    // A setting of the compiler plugin that names a property: the property.
    let plugin = "<project><properties><jdk>11</jdk></properties><build><plugins><plugin>\
        <artifactId>maven-compiler-plugin</artifactId><configuration><release>${jdk}</release>\
        </configuration></plugin></plugins></build></project>";
    let changed = pom_set_level(plugin, "21").unwrap();
    assert!(changed.contains("<jdk>21</jdk>") && changed.contains("<release>${jdk}</release>"));
    // A literal setting of the plugin.
    let literal = "<project><build><plugins><plugin>\
        <artifactId>maven-compiler-plugin</artifactId><configuration><source>1.8</source>\
        <target>1.8</target></configuration></plugin></plugins></build></project>";
    let changed = pom_set_level(literal, "11").unwrap();
    assert!(changed.contains("<source>11</source><target>11</target>"));
}

#[test]
fn a_pom_that_says_no_java_gets_a_property() {
    let pom = "<project>\n    <modelVersion>4.0.0</modelVersion>\n    <dependencies>\n    </dependencies>\n</project>\n";
    assert_eq!(
        pom_set_level(pom, "21").unwrap(),
        "<project>\n    <modelVersion>4.0.0</modelVersion>\n    <properties>\n        \
         <maven.compiler.release>21</maven.compiler.release>\n    </properties>\n    \
         <dependencies>\n    </dependencies>\n</project>\n"
    );
    assert_eq!(pom_set_level(pom, " "), None);
}

#[test]
fn a_dependency_is_added_to_the_project_not_to_a_plugin() {
    let added = pom_add_dependency(POM, "org.slf4j", "slf4j-api", "2.0.9", "compile").unwrap();
    let expected = POM.replace(
        "        </dependency>\n    </dependencies>\n    <build>",
        "        </dependency>\n        <dependency>\n            <groupId>org.slf4j</groupId>\n            \
         <artifactId>slf4j-api</artifactId>\n            <version>2.0.9</version>\n        \
         </dependency>\n    </dependencies>\n    <build>",
    );
    assert_eq!(added, expected);
    // Already there.
    assert_eq!(
        pom_add_dependency(POM, "org.junit", "junit", "5", "test"),
        None
    );
    // The one of the plugin is not the project's.
    assert!(pom_add_dependency(POM, "org.x", "y", "", "").is_some());
    // A pom without dependencies gets the section.
    let bare = "<project>\n    <modelVersion>4.0.0</modelVersion>\n</project>\n";
    let added = pom_add_dependency(bare, "a", "b", "1", "test").unwrap();
    assert!(
        added
            .contains("    <dependencies>\n        <dependency>\n            <groupId>a</groupId>")
    );
    assert!(
        added.contains(
            "<scope>test</scope>\n        </dependency>\n    </dependencies>\n</project>"
        )
    );
}

#[test]
fn a_dependency_is_taken_out_with_its_lines() {
    let removed = pom_remove_dependency(POM, "org.junit", "junit").unwrap();
    assert!(!removed.contains("org.junit"));
    assert!(removed.contains("<!-- The tests. -->\n    </dependencies>"));
    // The one of a plugin is not found, nor one that is not there.
    assert_eq!(pom_remove_dependency(POM, "org.x", "y"), None);
    assert_eq!(pom_remove_dependency(POM, "no", "such"), None);
}

#[test]
fn the_folders_of_a_pom_are_set_in_its_build() {
    let changed = pom_set_folder(POM, false, "src/main/java2/").unwrap();
    assert!(changed.contains(
        "    <build>\n        <sourceDirectory>src/main/java2</sourceDirectory>\n        <plugins>"
    ));
    let again = pom_set_folder(&changed, false, "src/other").unwrap();
    assert!(again.contains("<sourceDirectory>src/other</sourceDirectory>"));
    assert!(!again.contains("java2"));
    let bare = "<project>\n    <modelVersion>4.0.0</modelVersion>\n</project>\n";
    let changed = pom_set_folder(bare, true, "it").unwrap();
    assert!(changed.contains(
        "    <build>\n        <testSourceDirectory>it</testSourceDirectory>\n    </build>\n</project>"
    ));
}

#[test]
fn the_java_of_a_build_gradle_is_changed_where_it_is_said() {
    let kotlin =
        "java {\n    toolchain {\n        languageVersion = JavaLanguageVersion.of(17)\n    }\n}\n";
    assert_eq!(
        gradle_set_level(kotlin, "21").unwrap(),
        kotlin.replace("of(17)", "of(21)")
    );
    let groovy = "sourceCompatibility = JavaVersion.VERSION_1_8\ntargetCompatibility = '1.8'\n";
    assert_eq!(
        gradle_set_level(groovy, "17").unwrap(),
        "sourceCompatibility = JavaVersion.VERSION_17\ntargetCompatibility = '17'\n"
    );
    assert_eq!(
        gradle_set_level("kotlin { jvmToolchain(17) }\n", "1.8").unwrap(),
        "kotlin { jvmToolchain(8) }\n"
    );
    // Nothing said: a toolchain.
    assert_eq!(
        gradle_set_level("plugins { java }\n", "21").unwrap(),
        "plugins { java }\n\njava {\n    toolchain {\n        \
         languageVersion.set(JavaLanguageVersion.of(21))\n    }\n}\n"
    );
    assert_eq!(gradle_set_level(kotlin, "17"), None);
}

#[test]
fn a_gradle_dependency_is_added_and_taken_out_as_a_line() {
    let build = "plugins { java }\n\ndependencies {\n    implementation(\"org.a:b:1.0\")\n    \
                 testImplementation(libs.junit)\n}\n";
    let added = gradle_add_dependency(build, "implementation", "org.c:d:2", true).unwrap();
    assert_eq!(
        added,
        build.replace(
            "(libs.junit)\n}",
            "(libs.junit)\n    implementation(\"org.c:d:2\")\n}"
        )
    );
    assert_eq!(
        gradle_dependency_line("testImplementation", "org.junit:junit:4", false),
        "testImplementation 'org.junit:junit:4'"
    );
    assert_eq!(
        gradle_dependency_line("implementation", "libs.guava", false),
        "implementation libs.guava"
    );
    // The dependencies of `buildscript` are not the project's.
    let script = "buildscript {\n    dependencies {\n        classpath(\"x:y:1\")\n    }\n}\n";
    let added = gradle_add_dependency(script, "api", "a:b:1", true).unwrap();
    assert!(added.ends_with("}\n\ndependencies {\n    api(\"a:b:1\")\n}\n"));

    let library = Library {
        name: "org.a:b".into(),
        version: "1.0".into(),
        scope: "implementation".into(),
        declared: String::new(),
    };
    assert_eq!(
        gradle_remove_dependency(build, &library).unwrap(),
        "plugins { java }\n\ndependencies {\n    testImplementation(libs.junit)\n}\n"
    );
    // A library of the catalog, by its reference.
    let junit = Library {
        name: "junit:junit".into(),
        version: "4.13".into(),
        scope: "testImplementation".into(),
        declared: "libs.junit".into(),
    };
    assert!(
        !gradle_remove_dependency(build, &junit)
            .unwrap()
            .contains("junit")
    );
    // Not with another configuration.
    let other = Library {
        scope: "api".into(),
        ..library
    };
    assert_eq!(gradle_remove_dependency(build, &other), None);
}

#[test]
fn a_gradle_folder_is_a_source_set() {
    assert_eq!(
        gradle_add_folder("plugins { java }", true, "src/it/java").unwrap(),
        "plugins { java }\n\nsourceSets {\n    test {\n        java.srcDir(\"src/it/java\")\n    }\n}\n"
    );
}

#[test]
fn cargo_keys_are_changed_with_their_comment() {
    let manifest = "[package]\nname = \"a\"\nedition = \"2021\" # the edition\n";
    assert_eq!(
        cargo_set_package(manifest, "edition", "2024").unwrap(),
        "[package]\nname = \"a\"\nedition = \"2024\" # the edition\n"
    );
    let added = cargo_set_package(manifest, "rust-version", "1.85").unwrap();
    assert!(added.contains("rust-version = \"1.85\""));
    let inherited = "[package]\nname = \"a\"\nedition.workspace = true\n";
    assert_eq!(
        cargo_set_package(inherited, "edition", "2024"),
        Err(CargoError::Inherited)
    );
    assert_eq!(
        cargo_set_package("[workspace]\n", "edition", "2024"),
        Err(CargoError::Unreadable)
    );
}

#[test]
fn cargo_dependencies_are_added_and_taken_out() {
    let manifest = "[package]\nname = \"a\"\n\n[dependencies]\nserde = \"1\" # serialization\n";
    assert_eq!(
        cargo_add_dependency(manifest, "anyhow", "1.0", "normal").unwrap(),
        format!("{manifest}anyhow = \"1.0\"\n")
    );
    assert_eq!(cargo_add_dependency(manifest, "serde", "2", "normal"), None);
    let dev = cargo_add_dependency(manifest, "insta", "", "dev").unwrap();
    assert!(dev.contains("[dev-dependencies]\ninsta = \"*\""));
    assert!(dev.contains("serde = \"1\" # serialization"));
    let removed = cargo_remove_dependency(manifest, "serde", "normal").unwrap();
    assert!(!removed.contains("serde"));
    assert_eq!(cargo_remove_dependency(manifest, "serde", "dev"), None);
    let target = "[target.'cfg(windows)'.dependencies]\nwinapi = \"0.3\"\n";
    assert!(
        !cargo_remove_dependency(target, "winapi", "normal")
            .unwrap()
            .contains("winapi")
    );
}

#[test]
fn the_engines_of_a_package_json() {
    let package = "{\n  \"name\": \"a\",\n  \"version\": \"1.0.0\"\n}\n";
    assert_eq!(
        node_set_engines(package, ">=20").unwrap(),
        "{\n  \"name\": \"a\",\n  \"version\": \"1.0.0\",\n  \"engines\": {\n    \"node\": \">=20\"\n  }\n}\n"
    );
    let engines = "{\n  \"engines\": {\n    \"node\": \">=18\"\n  }\n}\n";
    assert_eq!(
        node_set_engines(engines, ">=20").unwrap(),
        engines.replace(">=18", ">=20")
    );
    let npm = "{\n  \"engines\": {\n    \"npm\": \">=9\"\n  }\n}\n";
    assert_eq!(
        node_set_engines(npm, "20").unwrap(),
        "{\n  \"engines\": {\n    \"node\": \"20\",\n    \"npm\": \">=9\"\n  }\n}\n"
    );
    assert_eq!(node_set_engines("not json", "20"), None);
    assert_eq!(node_set_engines(engines, ">=18"), None);
}

#[test]
fn node_packages_are_added_by_their_package_manager() {
    let dir = Path::new("/p/web");
    assert_eq!(
        node_command("pnpm", dir, "react", true, false),
        "pnpm --dir /p/web add -D react"
    );
    assert_eq!(
        node_command("npm", dir, "react", false, false),
        "npm install --prefix /p/web react"
    );
    assert_eq!(
        node_command("npm", dir, "react", false, true),
        "npm uninstall --prefix /p/web react"
    );
    assert_eq!(
        node_command("yarn", dir, "left-pad", false, true),
        "yarn --cwd /p/web remove left-pad"
    );
}

#[test]
fn the_preview_shows_the_lines_that_change() {
    assert_eq!(
        preview("a\nb\nc\n", "a\nB\nc\n"),
        [
            (' ', "a".to_string()),
            ('-', "b".to_string()),
            ('+', "B".to_string()),
            (' ', "c".to_string())
        ]
    );
    assert!(preview("same\n", "same\n").is_empty());
}

fn module(system: System, build_file: &str) -> Module {
    Module {
        system,
        name: "m".into(),
        dir: PathBuf::from("/p"),
        build_file: PathBuf::from("/p").join(build_file),
        sdk: None,
        level: None,
        folders: Vec::new(),
        libraries: Vec::new(),
    }
}

#[test]
fn a_change_of_the_dialog_goes_to_the_build_of_the_module() {
    let root = Path::new("/p");
    let gradle = module(System::Gradle, "build.gradle.kts");
    let add = Ask::Add {
        notation: "org.a:b".into(),
        version: "2.0".into(),
        scope: "testImplementation".into(),
    };
    assert_eq!(
        change(&gradle, root, "", &add),
        Ok(Outcome::Text(
            "\ndependencies {\n    testImplementation(\"org.a:b:2.0\")\n}\n".into()
        ))
    );
    let groovy = module(System::Gradle, "build.gradle");
    let catalog = Ask::Add {
        notation: "libs.guava".into(),
        version: String::new(),
        scope: "implementation".into(),
    };
    assert_eq!(
        change(&groovy, root, "dependencies {\n}\n", &catalog),
        Ok(Outcome::Text(
            "dependencies {\n    implementation libs.guava\n}\n".into()
        ))
    );
    let cargo = module(System::Cargo, "Cargo.toml");
    assert_eq!(
        change(
            &cargo,
            root,
            "[package]\nedition.workspace = true\n",
            &Ask::Level("2024".into())
        ),
        Err(Refusal::Inherited)
    );
    assert_eq!(
        change(
            &cargo,
            root,
            "[package]\nrust-version = \"1.85\"\n",
            &Ask::Sdk("Rust 1.85+".into())
        ),
        Err(Refusal::Unchanged)
    );
    let node = module(System::Node, "package.json");
    let add = Ask::Add {
        notation: "vitest".into(),
        version: "3".into(),
        scope: "dev".into(),
    };
    match change(&node, root, "{}", &add) {
        Ok(Outcome::Command(command)) => assert!(command.ends_with("--save-dev vitest@3")),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        change(
            &node,
            root,
            "{}",
            &Ask::Folder {
                test: false,
                rel: "src".into()
            }
        ),
        Err(Refusal::Unsupported)
    );
}

#[test]
fn the_sdk_field_starts_with_what_the_build_writes() {
    let mut cargo = module(System::Cargo, "Cargo.toml");
    cargo.sdk = Some("Rust 1.85+".into());
    assert_eq!(sdk_draft(&cargo), "1.85");
    cargo.sdk = Some("Rust stable".into());
    assert_eq!(sdk_draft(&cargo), "", "a channel is not a rust-version");
    let mut node = module(System::Node, "package.json");
    node.sdk = Some("Node.js >=20".into());
    assert_eq!(sdk_draft(&node), ">=20");
}
