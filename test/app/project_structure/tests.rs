use super::*;
use std::fs;

/// A folder of its own for a test, empty.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-structure-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn the_java_of_a_pom() {
    let properties = "<project><properties><java.version>17</java.version>\
        <maven.compiler.release>21</maven.compiler.release></properties></project>";
    assert_eq!(pom_java_level(properties).as_deref(), Some("21"));
    let spring = "<project><properties><java.version>17</java.version></properties></project>";
    assert_eq!(pom_java_level(spring).as_deref(), Some("17"));
    let plugin = "<project><properties><jdk>11</jdk></properties><build><plugins><plugin>\
        <artifactId>maven-compiler-plugin</artifactId><configuration><source>${jdk}</source>\
        </configuration></plugin><plugin><artifactId>build-helper-maven-plugin</artifactId>\
        <configuration><source>src/gen</source></configuration></plugin></plugins></build></project>";
    assert_eq!(pom_java_level(plugin).as_deref(), Some("11"));
    assert_eq!(pom_java_level("<project></project>"), None);
}

#[test]
fn maven_modules_follow_the_pom_tree() {
    let root = scratch("maven");
    write(
        &root,
        "pom.xml",
        "<project><groupId>shop</groupId><artifactId>parent</artifactId><version>1</version>\
         <packaging>pom</packaging><properties><maven.compiler.release>17</maven.compiler.release>\
         </properties><modules><module>api</module><module>web/pom.xml</module></modules></project>",
    );
    write(
        &root,
        "api/pom.xml",
        "<project><parent><groupId>shop</groupId><version>1</version></parent>\
         <artifactId>api</artifactId><dependencies><dependency><groupId>org.junit</groupId>\
         <artifactId>junit</artifactId><version>5</version><scope>test</scope></dependency>\
         </dependencies></project>",
    );
    write(&root, "api/src/main/java/A.java", "");
    write(&root, "api/src/test/java/ATest.java", "");
    write(
        &root,
        "web/pom.xml",
        "<project><artifactId>web</artifactId><name>Web site</name></project>",
    );
    // Not a module of the tree.
    write(
        &root,
        "stray/pom.xml",
        "<project><artifactId>stray</artifactId></project>",
    );
    let modules = maven_modules(&root);
    let names: Vec<&str> = modules.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["parent", "api", "Web site"]);
    assert_eq!(modules[1].level.as_deref(), Some("17"));
    assert_eq!(modules[1].rel(&root), "api");
    assert_eq!(
        modules[1].folders,
        [
            (FolderKind::Sources, "src/main/java".to_string()),
            (FolderKind::Tests, "src/test/java".to_string())
        ]
    );
    assert_eq!(
        modules[1].libraries,
        [Library {
            name: "org.junit:junit".into(),
            version: "5".into(),
            scope: "test".into(),
            declared: String::new()
        }]
    );
    assert_eq!(modules[2].build_file, root.join("web/pom.xml"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_java_and_the_dependencies_of_a_build_gradle() {
    let kotlin =
        "java {\n    toolchain {\n        languageVersion = JavaLanguageVersion.of(21)\n    }\n}\n";
    assert_eq!(
        gradle_java(kotlin),
        (Some("Java 21".to_string()), Some("21".to_string()))
    );
    let groovy = "sourceCompatibility = JavaVersion.VERSION_1_8\n";
    assert_eq!(gradle_java(groovy), (None, Some("1.8".to_string())));
    assert_eq!(
        gradle_java("kotlin { jvmToolchain(17) }").0.as_deref(),
        Some("Java 17")
    );
    let build = "dependencies {\n    implementation(\"org.a:b:1.0\")\n    implementation(platform(\"org.c:bom:2\"))\n    testImplementation 'org.junit:junit:5'\n    api(project(\":core\"))\n    runtimeOnly(libs.postgres)\n}\n";
    let libraries = gradle_libraries(build);
    let shown: Vec<(&str, &str, &str)> = libraries
        .iter()
        .map(|l| (l.name.as_str(), l.version.as_str(), l.scope.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("org.a:b", "1.0", "implementation"),
            ("org.c:bom", "2", "implementation"),
            ("org.junit:junit", "5", "testImplementation"),
            ("project :core", "", "api"),
            ("libs.postgres", "", "runtimeOnly")
        ]
    );
}

#[test]
fn gradle_subprojects_take_the_java_of_the_root() {
    let root = scratch("gradle");
    write(
        &root,
        "settings.gradle.kts",
        "rootProject.name = \"shop\"\ninclude(\"app\")\n",
    );
    write(
        &root,
        "build.gradle.kts",
        "subprojects { java { toolchain { languageVersion.set(JavaLanguageVersion.of(17)) } } }",
    );
    write(
        &root,
        "app/build.gradle.kts",
        "dependencies { implementation(\"org.a:b:1.0\") }",
    );
    write(&root, "app/src/main/kotlin/App.kt", "");
    let modules = gradle_modules(&root);
    assert_eq!(modules.len(), 2);
    assert_eq!(modules[1].name, "app");
    assert_eq!(modules[1].sdk.as_deref(), Some("Java 17"));
    assert_eq!(modules[1].level.as_deref(), Some("17"));
    assert_eq!(
        modules[1].folders,
        [(FolderKind::Sources, "src/main/kotlin".to_string())]
    );
    assert_eq!(modules[1].libraries.len(), 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn workspace_patterns_are_expanded() {
    let root = scratch("expand");
    for dir in [
        "crates/a",
        "crates/b",
        "crates/skip",
        "apps/web/site",
        "node_modules/x",
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    let rel = |dirs: Vec<PathBuf>| -> Vec<String> {
        dirs.iter()
            .map(|d| {
                d.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    };
    assert_eq!(
        rel(expand(&root, &["crates/*".into()], &["crates/skip".into()])),
        ["crates/a", "crates/b"]
    );
    assert_eq!(
        rel(expand(&root, &["crates/*".into(), "!crates/b".into()], &[])),
        ["crates/a", "crates/skip"]
    );
    assert_eq!(
        rel(expand(&root, &["./apps/**".into()], &[])),
        ["apps", "apps/web", "apps/web/site"]
    );
    assert_eq!(
        rel(expand(&root, &["missing".into()], &[])),
        Vec::<String>::new()
    );
    assert!(wildcard("pkg-*", "pkg-core"));
    assert!(!wildcard("pkg-*", "core"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cargo_workspace_members_inherit_the_workspace() {
    let root = scratch("cargo");
    write(
        &root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nedition = \"2024\"\n\n[workspace.dependencies]\nserde = \"1.0\"\n",
    );
    write(
        &root,
        "rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.90.0\"\n",
    );
    write(
        &root,
        "crates/core/Cargo.toml",
        "[package]\nname = \"core\"\nedition.workspace = true\n\n[dependencies]\nserde = { workspace = true }\nlocal = { path = \"../local\" }\n\n[dev-dependencies]\ninsta = \"1\"\n",
    );
    write(&root, "crates/core/src/lib.rs", "");
    write(
        &root,
        "crates/old/Cargo.toml",
        "[package]\nname = \"old\"\nrust-version = \"1.70\"\n",
    );
    let modules = cargo_modules(&root);
    let names: Vec<&str> = modules.iter().map(|m| m.name.as_str()).collect();
    // The root is a virtual workspace: not a module.
    assert_eq!(names, ["core", "old"]);
    assert_eq!(modules[0].level.as_deref(), Some("2024"));
    assert_eq!(modules[0].sdk.as_deref(), Some("Rust 1.90.0"));
    assert_eq!(modules[1].level.as_deref(), Some("2015"));
    assert_eq!(
        modules[0].folders,
        [(FolderKind::Sources, "src".to_string())]
    );
    let libraries: Vec<(&str, &str, &str)> = modules[0]
        .libraries
        .iter()
        .map(|l| (l.name.as_str(), l.version.as_str(), l.scope.as_str()))
        .collect();
    assert_eq!(
        libraries,
        [
            ("serde", "1.0", "normal"),
            ("local", "path: ../local", "normal"),
            ("insta", "1", "dev")
        ]
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn node_workspaces_of_npm_and_pnpm() {
    let root = scratch("node");
    write(
        &root,
        "package.json",
        r#"{"name": "mono", "workspaces": ["packages/*"], "engines": {"node": ">=20"}, "devDependencies": {"typescript": "^5.4.0"}}"#,
    );
    write(
        &root,
        "packages/ui/package.json",
        r#"{"name": "@mono/ui", "dependencies": {"react": "18.2.0"}}"#,
    );
    write(
        &root,
        "packages/ui/tsconfig.json",
        r#"{ "compilerOptions": { "target": "ES2022" } }"#,
    );
    write(&root, "packages/ui/src/index.ts", "");
    // Outside the workspace.
    write(&root, "examples/demo/package.json", r#"{"name": "demo"}"#);
    let modules = node_modules(&root);
    let names: Vec<&str> = modules.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["mono", "@mono/ui"]);
    assert_eq!(modules[0].sdk.as_deref(), Some("Node.js >=20"));
    // The engines of the root are its own.
    assert_eq!(modules[1].sdk, None);
    assert_eq!(modules[1].level.as_deref(), Some("TypeScript ES2022"));
    assert_eq!(modules[1].libraries[0].name, "react");
    assert_eq!(modules[0].libraries[0].scope, "dev");

    let pnpm = scratch("pnpm");
    write(&pnpm, "package.json", r#"{"name": "root"}"#);
    write(&pnpm, ".nvmrc", "22\n");
    write(
        &pnpm,
        "pnpm-workspace.yaml",
        "packages:\n  - 'apps/*'\n  - '!apps/old'\n",
    );
    write(&pnpm, "apps/site/package.json", r#"{"name": "site"}"#);
    write(&pnpm, "apps/old/package.json", r#"{"name": "old"}"#);
    assert_eq!(workspace_patterns(&pnpm), ["apps/*", "!apps/old"]);
    let modules = node_modules(&pnpm);
    let names: Vec<&str> = modules.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["root", "site"]);
    assert_eq!(modules[1].sdk.as_deref(), Some("Node.js 22"));
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&pnpm);
}

#[test]
fn every_build_of_the_demo_project() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("test/fixtures/demo");
    let systems: HashSet<&str> = modules(&demo).iter().map(|m| m.system.name()).collect();
    assert!(!systems.is_empty());
}

#[test]
fn the_libraries_of_the_version_catalog_are_resolved() {
    let root = scratch("catalog");
    write(
        &root,
        "settings.gradle.kts",
        "rootProject.name = \"shop\"\n",
    );
    write(
        &root,
        "gradle/libs.versions.toml",
        "[versions]\njava = \"21\"\ngroovy = \"3.0.5\"\n\n[libraries]\n\
         groovy-core = { module = \"org.codehaus.groovy:groovy\", version.ref = \"groovy\" }\n\
         groovy-json = { module = \"org.codehaus.groovy:groovy-json\", version.ref = \"groovy\" }\n\
         guava = \"com.google.guava:guava:33.0.0-jre\"\n\n\
         [bundles]\ngroovy = [\"groovy-core\", \"groovy-json\"]\n",
    );
    write(
        &root,
        "build.gradle.kts",
        "java { toolchain { languageVersion = JavaLanguageVersion.of(libs.versions.java.get()) } }\n\
         dependencies {\n    implementation(libs.guava)\n    testImplementation(libs.bundles.groovy)\n    \
         runtimeOnly(libs.unknown)\n}\n",
    );
    let modules = gradle_modules(&root);
    assert_eq!(modules[0].sdk.as_deref(), Some("Java 21"));
    let shown: Vec<(&str, &str, &str, &str)> = modules[0]
        .libraries
        .iter()
        .map(|l| {
            (
                l.name.as_str(),
                l.version.as_str(),
                l.scope.as_str(),
                l.declared.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "com.google.guava:guava",
                "33.0.0-jre",
                "implementation",
                "libs.guava"
            ),
            (
                "org.codehaus.groovy:groovy",
                "3.0.5",
                "testImplementation",
                "libs.bundles.groovy"
            ),
            (
                "org.codehaus.groovy:groovy-json",
                "3.0.5",
                "testImplementation",
                "libs.bundles.groovy"
            ),
            ("libs.unknown", "", "runtimeOnly", ""),
        ]
    );
    let _ = fs::remove_dir_all(&root);
}
