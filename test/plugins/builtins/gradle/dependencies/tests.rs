use super::*;

const APP: &str = include_str!("../../../../fixtures/gradle/dependencies-app.txt");
const ROOT: &str = include_str!("../../../../fixtures/gradle/dependencies-root.txt");

fn configuration<'a>(all: &'a [Configuration], name: &str) -> &'a Configuration {
    all.iter().find(|c| c.name == name).expect(name)
}

#[test]
fn configurations_are_read_in_the_order_of_the_report() {
    let all = parse(APP);
    let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "annotationProcessor",
            "compileClasspath",
            "implementation",
            "testRuntimeClasspath"
        ]
    );
    assert!(all[0].dependencies.is_empty());
    assert_eq!(
        all[1].description,
        "Compile classpath for source set 'main'."
    );
    assert!(!all[1].declared_only);
    assert!(all[2].declared_only);
    assert_eq!(
        all[2].description,
        "Implementation dependencies for the 'main' feature."
    );
}

#[test]
fn the_tree_is_nested_by_its_indentation() {
    let all = parse(APP);
    let compile = configuration(&all, "compileClasspath");
    let names: Vec<&str> = compile
        .dependencies
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "project :core",
            "org.springframework.boot:spring-boot-starter-web",
            "com.google.guava:guava",
            "com.google.guava:guava",
            "org.slf4j:slf4j-api",
            "com.example:missing"
        ]
    );
    let web = &compile.dependencies[1];
    assert_eq!(web.children.len(), 2);
    let starter = &web.children[0];
    assert_eq!(starter.name, "org.springframework.boot:spring-boot-starter");
    assert_eq!(starter.children[1].name, "org.yaml:snakeyaml");
    let core = &starter.children[0].children[0];
    assert_eq!(core.name, "org.springframework:spring-core");
    assert_eq!(core.children[0].name, "org.springframework:spring-jcl");
    let webmvc = &web.children[1];
    assert!(webmvc.children[0].repeated);
    assert!(webmvc.children[0].children.is_empty());
}

#[test]
fn versions_and_marks_are_read() {
    let all = parse(APP);
    let compile = &configuration(&all, "compileClasspath").dependencies;
    // A version chosen by a platform: none asked for.
    assert_eq!(compile[1].requested, "");
    assert_eq!(compile[1].resolved.as_deref(), Some("3.2.0"));
    assert_eq!(compile[1].version(), "3.2.0");
    assert_eq!(compile[1].detail(), "→ 3.2.0");
    // A conflict won by a newer version.
    assert_eq!(compile[2].requested, "31.1-jre");
    assert_eq!(compile[2].version(), "32.1.3-jre");
    assert_eq!(compile[2].detail(), "31.1-jre → 32.1.3-jre");
    assert!(compile[3].constraint);
    assert_eq!(compile[3].detail(), "32.1.3-jre (c)");
    assert_eq!(compile[4].requested, "{strictly 2.0.9}");
    assert!(compile[5].failed);
    assert_eq!(compile[5].detail(), "1.0 FAILED");
    let declared = &configuration(&all, "implementation").dependencies;
    assert!(declared.iter().all(|d| d.unresolved));
    assert_eq!(declared[0].name, "project core");
    let test = &configuration(&all, "testRuntimeClasspath").dependencies;
    assert_eq!(test[1].name, "project :core");
    assert!(test[1].repeated);
}

#[test]
fn entries_of_every_shape() {
    let plain = parse_entry("org.a:b:1.0");
    assert_eq!(
        (
            plain.name.as_str(),
            plain.requested.as_str(),
            plain.resolved
        ),
        ("org.a:b", "1.0", None)
    );
    let both = parse_entry("org.a:b:1.0 -> 2.0 (*)");
    assert_eq!(both.resolved.as_deref(), Some("2.0"));
    assert!(both.repeated);
    let substituted = parse_entry("org.a:b:1.0 -> project :lib");
    assert_eq!(substituted.resolved.as_deref(), Some("project :lib"));
    let classifier = parse_entry("org.a:b:1.0:jdk8");
    assert_eq!(classifier.requested, "1.0:jdk8");
    let odd = parse_entry("something");
    assert_eq!(odd.name, "something");
    let marks = parse_entry("org.a:b:1.0 (c) (*)");
    assert!(marks.constraint && marks.repeated);
}

#[test]
fn headers_and_footers_are_not_configurations() {
    let all = parse(ROOT);
    let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "compileClasspath",
            "runtimeClasspath",
            "testCompileClasspath"
        ]
    );
    assert_eq!(all[0].dependencies.len(), 1);
    assert!(all[2].dependencies.is_empty());
    assert!(parse("").is_empty());
}

#[test]
fn the_filter_keeps_the_way_to_what_matches() {
    let all = parse(APP);
    let compile = configuration(&all, "compileClasspath");
    assert!(compile.kept(""));
    assert!(compile.kept("snakeyaml"));
    assert!(compile.kept("classpath"));
    assert!(!compile.kept("hibernate"));
    let web = &compile.dependencies[1];
    assert!(web.kept("snakeyaml"));
    assert!(!web.matches("snakeyaml"));
    assert!(web.children[0].children[1].matches("snakeyaml"));
    assert!(!compile.dependencies[0].kept("snakeyaml"));
    // A version is searched too.
    assert!(compile.dependencies[2].matches("32.1"));
}

#[test]
fn only_the_dependencies_wait_for_an_opening() {
    assert!(super::super::open_by_default(":app"));
    assert!(super::super::open_by_default(":app#tasks"));
    assert!(!super::super::open_by_default(":app#tasks#build"));
    assert!(!super::super::open_by_default(":app#deps"));
    assert!(!super::super::open_by_default(":app#deps#compileClasspath"));
}
