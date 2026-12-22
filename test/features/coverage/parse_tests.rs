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
