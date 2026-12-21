use super::*;

fn method(name: &str) -> Method {
    Method {
        name: name.into(),
        parameters: Vec::new(),
        declaring: "Animal".into(),
        unimplemented: true,
        raw: serde_json::json!({"name": name}),
    }
}

#[test]
fn the_methods_to_implement_are_all_checked_and_none_to_override() {
    assert_eq!(initial_checks(Members::Implement, 3), [true, true, true]);
    assert_eq!(initial_checks(Members::Override, 2), [false, false]);
}

#[test]
fn only_the_checked_methods_are_written_in_their_order() {
    let methods = [method("a"), method("b"), method("c")];
    let names: Vec<String> = chosen(&methods, &[true, false, true])
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(names, ["a", "c"]);
    assert!(chosen(&methods, &[false; 3]).is_empty());
}
