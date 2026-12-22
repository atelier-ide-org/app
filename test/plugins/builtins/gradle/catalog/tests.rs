use super::*;

const CATALOG: &str = r#"
# The versions of the build.
[versions]
groovy = "3.0.5"
checkstyle = "8.37"
kotlin = { strictly = "2.0.0" }

[libraries]
groovy-core = { module = "org.codehaus.groovy:groovy", version.ref = "groovy" }
groovy-json = { group = "org.codehaus.groovy", name = "groovy-json", version = { ref = "groovy" } }
commons-lang3 = { group = "org.apache.commons", name = "commons-lang3", version = { strictly = "[3.8, 4.0[", prefer = "3.9" } }
junit = "junit:junit:4.13.2"
spring_boot_starter = { module = "org.springframework.boot:spring-boot-starter" }

[bundles]
groovy = ["groovy-core", "groovy-json"]

[plugins]
versions = { id = "com.github.ben-manes.versions", version = "0.45.0" }
kotlin-jvm = { id = "org.jetbrains.kotlin.jvm", version.ref = "kotlin" }
"#;

#[test]
fn a_catalog_reads_its_four_tables() {
    let catalog = Catalog::parse(CATALOG).unwrap();
    assert_eq!(catalog.version("groovy"), Some("3.0.5"));
    assert_eq!(catalog.version("kotlin"), Some("2.0.0"));
    let modules: Vec<(&str, &str, &str)> = (catalog.libraries.iter())
        .map(|e| (e.alias.as_str(), e.module.as_str(), e.version.as_str()))
        .collect();
    assert_eq!(
        modules,
        [
            ("groovy-core", "org.codehaus.groovy:groovy", "3.0.5"),
            ("groovy-json", "org.codehaus.groovy:groovy-json", "3.0.5"),
            (
                "commons-lang3",
                "org.apache.commons:commons-lang3",
                "[3.8, 4.0["
            ),
            ("junit", "junit:junit", "4.13.2"),
            (
                "spring_boot_starter",
                "org.springframework.boot:spring-boot-starter",
                ""
            ),
        ]
    );
    assert_eq!(
        catalog.bundles,
        [(
            "groovy".to_string(),
            vec!["groovy-core".to_string(), "groovy-json".to_string()]
        )]
    );
    assert_eq!(catalog.plugins[1].module, "org.jetbrains.kotlin.jvm");
    assert_eq!(catalog.plugins[1].version, "2.0.0");
    assert!(!catalog.is_empty());
    assert!(Catalog::parse("not = [toml").is_none());
}

#[test]
fn references_of_a_build_file_are_resolved() {
    let catalog = Catalog::parse(CATALOG).unwrap();
    let library = |reference: &str| match catalog.resolve(reference) {
        Some(Resolved::Library(entry)) => Some(entry.module.as_str()),
        _ => None,
    };
    // The dashes and underscores of an alias are dots in the build file.
    assert_eq!(
        library("libs.groovy.core"),
        Some("org.codehaus.groovy:groovy")
    );
    assert_eq!(
        library("libs.spring.boot.starter"),
        Some("org.springframework.boot:spring-boot-starter")
    );
    assert_eq!(library("libs.junit.get()"), Some("junit:junit"));
    assert_eq!(library("libs.nothing"), None);
    assert_eq!(library("other.groovy.core"), None);
    assert_eq!(
        catalog.resolve("libs.versions.checkstyle"),
        Some(Resolved::Version("8.37"))
    );
    match catalog.resolve("libs.bundles.groovy") {
        Some(Resolved::Bundle(members)) => assert_eq!(members.len(), 2),
        other => panic!("{other:?}"),
    }
    match catalog.resolve("libs.plugins.kotlin.jvm") {
        Some(Resolved::Plugin(plugin)) => assert_eq!(plugin.version, "2.0.0"),
        other => panic!("{other:?}"),
    }
    assert_eq!(accessor("groovy-core_x"), "groovy.core.x");
}
