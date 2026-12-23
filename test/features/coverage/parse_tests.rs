use super::*;

const COBERTURA: &str = r#"<?xml version="1.0" ?>
<coverage version="7.4" line-rate="0.75" branch-rate="0.5">
  <sources>
    <source>/work/project</source>
  </sources>
  <packages>
    <package name="pkg">
      <classes>
        <class name="calc.py" filename="pkg/calc.py">
          <methods>
            <method name="add"><lines><line number="2" hits="9"/></lines></method>
          </methods>
          <lines>
            <line number="1" hits="1"/>
            <line number="2" hits="3" branch="true" condition-coverage="50% (1/2)" missing-branches="4"/>
            <line number="4" hits="0"/>
          </lines>
        </class>
      </classes>
    </package>
  </packages>
</coverage>"#;

const JACOCO: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<!DOCTYPE report PUBLIC "-//JACOCO//DTD Report 1.1//EN" "report.dtd">
<report name="demo">
  <package name="com/acme">
    <class name="com/acme/Calc" sourcefilename="Calc.java">
      <method name="add" desc="(II)I" line="5"><counter type="LINE" missed="0" covered="1"/></method>
    </class>
    <sourcefile name="Calc.java">
      <line nr="5" mi="0" ci="4" mb="1" cb="1"/>
      <line nr="8" mi="3" ci="0" mb="0" cb="0"/>
      <counter type="LINE" missed="1" covered="1"/>
    </sourcefile>
  </package>
</report>"#;

#[test]
fn cobertura_gives_the_lines_of_each_class_once_with_its_branches() {
    let files = cobertura(COBERTURA, Path::new("/elsewhere"));
    assert_eq!(files.len(), 1);
    let (path, file) = &files[0];
    assert!(path.ends_with("pkg/calc.py"), "{}", path.display());
    assert!(path.starts_with("/work/project"));
    // The line of the method is not counted again.
    assert_eq!(
        file.lines.iter().map(|(l, h)| (*l, *h)).collect::<Vec<_>>(),
        [(1, 1), (2, 3), (4, 0)]
    );
    assert_eq!(file.branches, [(2, true), (2, false)]);
}

#[test]
fn jacoco_gives_the_covered_instructions_and_branches_of_each_line() {
    let files = jacoco(JACOCO, |rel| PathBuf::from("/m/src/main/java").join(rel));
    assert_eq!(files.len(), 1);
    let (path, file) = &files[0];
    assert_eq!(
        path,
        &PathBuf::from("/m/src/main/java").join("com/acme/Calc.java")
    );
    assert_eq!(file.lines.get(&5), Some(&4));
    assert_eq!(file.lines.get(&8), Some(&0));
    assert_eq!(file.branches, [(5, true), (5, false)]);
}

#[test]
fn the_kind_of_a_report_is_known_by_its_name_then_its_text() {
    assert_eq!(Format::of(Path::new("lcov.info"), ""), Some(Format::Lcov));
    assert_eq!(Format::of(Path::new("x.xml"), JACOCO), Some(Format::Jacoco));
    assert_eq!(
        Format::of(Path::new("coverage.xml"), COBERTURA),
        Some(Format::Cobertura)
    );
    assert_eq!(
        Format::of(Path::new("out.txt"), "TN:\nSF:a.rs\n"),
        Some(Format::Lcov)
    );
    assert_eq!(Format::of(Path::new("notes.txt"), "hello"), None);
}

#[test]
fn every_format_is_read_into_the_same_coverage() {
    let lcov = read(
        "SF:src/a.rs\nDA:3,2\nend_of_record\n",
        Format::Lcov,
        Path::new("/p"),
    );
    let files: Vec<_> = lcov.files().collect();
    assert_eq!(files.len(), 1);
    assert!(files[0].0.ends_with("src/a.rs"));
    let cobertura = read(COBERTURA, Format::Cobertura, Path::new("/p"));
    assert_eq!(cobertura.files().count(), 1);
}

#[test]
fn a_java_file_is_looked_for_in_the_source_folders_of_its_module() {
    let dir = std::env::temp_dir().join(format!("atelier-jacoco-{}", std::process::id()));
    let test = dir.join("src/test/java/com/acme");
    std::fs::create_dir_all(&test).unwrap();
    std::fs::write(test.join("CalcTest.java"), "class CalcTest {}").unwrap();
    std::fs::write(dir.join("pom.xml"), "<project/>").unwrap();
    assert_eq!(
        java_source(&dir, "com/acme/CalcTest.java"),
        dir.join("src/test/java").join("com/acme/CalcTest.java")
    );
    assert_eq!(
        java_source(&dir, "com/acme/Missing.java"),
        dir.join("src/main/java").join("com/acme/Missing.java")
    );
    let report = dir.join("target/site/jacoco/jacoco.xml");
    assert_eq!(module_of(&report), dir);
    let _ = std::fs::remove_dir_all(&dir);
}

const GO_COVER: &str = "mode: atomic
example.com/app/calc/calc.go:3.24,4.12 1 5
example.com/app/calc/calc.go:4.12,6.3 1 0
example.com/app/calc/calc.go:7.2,7.10 1 5
example.com/app/calc/calc.go:3.24,4.12 1 2
github.com/other/lib/x.go:1.1,2.2 1 1
command-line-arguments/main.go:1.13,2.2 1 1
";

#[test]
fn a_cover_profile_of_go_gives_the_lines_of_the_files_of_the_module() {
    let module = Path::new("/m");
    let files = go_cover(GO_COVER, &module.join("cmd"), module, "example.com/app");
    // The package of another module is not in the project.
    assert_eq!(files.len(), 2);
    let (path, main) = &files[0];
    assert_eq!(path, &module.join("cmd").join("main.go"));
    assert_eq!(main.lines.get(&1), Some(&1));
    let (path, calc) = &files[1];
    assert_eq!(path, &module.join("calc/calc.go"));
    // The block listed twice counts its runs once each; a line takes its most run block.
    assert_eq!(
        calc.lines.iter().map(|(l, h)| (*l, *h)).collect::<Vec<_>>(),
        [(3, 7), (4, 7), (5, 0), (6, 0), (7, 5)]
    );
    // The line of the `if`, shared by two blocks, has a branch for each.
    assert_eq!(calc.branches, [(4, true), (4, false)]);
}

#[test]
fn a_cover_profile_names_windows_paths_with_their_colon() {
    let text = "mode: set\nC:/src/app/a.go:2.1,3.2 1 1\n";
    let files = go_cover(text, Path::new("/x"), Path::new("/x"), "");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, PathBuf::from("C:/src/app/a.go"));
    assert_eq!(files[0].1.lines.get(&3), Some(&1));
}

#[test]
fn a_cover_profile_is_known_by_its_mode_line() {
    assert_eq!(
        Format::of(Path::new("atelier.out"), GO_COVER),
        Some(Format::GoCover)
    );
}

#[test]
fn coverlet_names_a_file_under_one_of_its_sources_and_says_true() {
    let dir = std::env::temp_dir().join(format!("atelier-coverlet-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    std::fs::write(dir.join("b/Calc.cs"), "class Calc {}").unwrap();
    let text = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<coverage line-rate="0.5" branch-rate="0.5" version="1.9">
  <sources>
    <source>{a}</source>
    <source>{b}</source>
  </sources>
  <packages><package name="Calc"><classes>
    <class name="Calc" filename="Calc.cs">
      <methods />
      <lines>
        <line number="3" hits="2" branch="True" condition-coverage="50% (1/2)" />
        <line number="5" hits="0" branch="False" />
      </lines>
    </class>
  </classes></package></packages>
</coverage>"#,
        a = dir.join("a").display(),
        b = dir.join("b").display()
    );
    let files = cobertura(&text, Path::new("/elsewhere"));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, dir.join("b").join("Calc.cs"));
    assert_eq!(files[0].1.branches, [(3, true), (3, false)]);
    assert_eq!(files[0].1.lines.get(&5), Some(&0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_kotlin_file_may_leave_out_the_first_folders_of_its_package() {
    let dir = std::env::temp_dir().join(format!("atelier-kotlin-src-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src/main/kotlin/util")).unwrap();
    std::fs::write(dir.join("src/main/kotlin/util/Text.kt"), "fun x() = 1").unwrap();
    assert_eq!(
        java_source(&dir, "com/acme/util/Text.kt"),
        dir.join("src/main/kotlin").join("util/Text.kt")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
