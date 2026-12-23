use super::*;

const URI: &str = "file:///p/src/com/acme/Foo.java";

fn code_action_params() -> Value {
    json!({
        "textDocument": {"uri": URI},
        "range": {"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 4}},
        "context": {"diagnostics": []},
    })
}

#[test]
fn the_kinds_have_the_names_of_jdtls() {
    assert_eq!(MoveKind::Resource.id(), "moveResource");
    assert_eq!(MoveKind::StaticMember.id(), "moveStaticMember");
    assert_eq!(MoveKind::InstanceMethod.id(), "moveInstanceMethod");
    assert_eq!(MoveKind::of_command("moveFile"), Some(MoveKind::Resource));
    assert_eq!(
        MoveKind::of_command("moveInstanceMethod"),
        Some(MoveKind::InstanceMethod)
    );
    assert_eq!(MoveKind::of_command("moveType"), None);
    assert!(!MoveKind::StaticMember.lists_destinations());
    assert!(MoveKind::Resource.lists_destinations());
}

#[test]
fn a_code_action_gives_the_move_to_ask() {
    let member = request_from_arguments(&[
        json!("moveStaticMember"),
        code_action_params(),
        json!({"displayName": "helper()", "enclosingTypeName": "Foo", "memberType": 8}),
    ])
    .unwrap();
    assert_eq!(member.kind, MoveKind::StaticMember);
    assert_eq!(member.source_uris, vec![URI.to_string()]);
    assert_eq!(member.params, code_action_params());
    assert_eq!(member.name, "helper()");

    // A file: the address jdtls gives, no parameters.
    let file = request_from_arguments(&[
        json!("moveFile"),
        code_action_params(),
        json!({"uri": "file:///p/src/Other.java"}),
    ])
    .unwrap();
    assert_eq!(file.kind, MoveKind::Resource);
    assert_eq!(
        file.source_uris,
        vec!["file:///p/src/Other.java".to_string()]
    );
    assert_eq!(file.params, Value::Null);
    assert_eq!(file.name, "Other.java");

    // Without what jdtls says of it, the document of the parameters.
    let method = request_from_arguments(&[json!("moveInstanceMethod"), code_action_params()]);
    assert_eq!(method.unwrap().name, "Foo.java");

    assert!(request_from_arguments(&[json!("extractMethod"), code_action_params()]).is_none());
    assert!(request_from_arguments(&[json!("moveInstanceMethod")]).is_none());
    assert!(request_from_arguments(&[]).is_none());
}

#[test]
fn the_messages_carry_the_kind_the_files_and_the_destination() {
    let request = resource_request(URI);
    assert_eq!(request.name, "Foo.java");
    assert_eq!(
        destinations_params(&request),
        json!({"moveKind": "moveResource", "sourceUris": [URI], "params": null})
    );
    let package = json!({"displayName": "com.acme.util", "uri": "file:///p/src/com/acme/util"});
    assert_eq!(
        move_params(&request, &package, true),
        json!({
            "moveKind": "moveResource",
            "sourceUris": [URI],
            "params": null,
            "destination": package,
            "updateReferences": true,
        })
    );
}

#[test]
fn packages_are_listed_without_the_one_of_the_file() {
    let answer = json!({"destinations": [
        {"displayName": "com.acme", "project": "app", "isParentOfSelectedFile": true},
        {"displayName": "com.acme.util", "project": "app", "uri": "file:///u"},
        {"displayName": "", "project": "app", "isDefaultPackage": true},
    ]});
    let found = destinations_from_server(MoveKind::Resource, &answer).unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].label, "com.acme.util");
    assert_eq!(found[0].detail, "app");
    assert_eq!(found[0].value["uri"], "file:///u");
    assert_eq!(found[1].label, tr!("move_default_package"));
}

#[test]
fn the_types_a_method_can_go_to_are_its_fields_and_parameters() {
    let answer = json!({"destinations": [
        {"bindingKey": "k1", "name": "repo", "type": "Repository", "isField": true},
        {"bindingKey": "k2", "name": "other", "type": "Bar", "isField": false},
    ]});
    let found = destinations_from_server(MoveKind::InstanceMethod, &answer).unwrap();
    assert_eq!(found[0].label, "Repository repo");
    assert_eq!(found[0].detail, tr!("move_field"));
    assert_eq!(found[1].detail, tr!("move_parameter"));
    // Sent back as jdtls gave it.
    assert_eq!(found[1].value["bindingKey"], "k2");
}

#[test]
fn the_error_of_jdtls_is_shown_and_no_list_is_none() {
    let answer = json!({"errorMessage": "Cannot move", "destinations": []});
    assert_eq!(
        destinations_from_server(MoveKind::Resource, &answer),
        Err("Cannot move".to_string())
    );
    assert_eq!(
        destinations_from_server(MoveKind::InstanceMethod, &Value::Null),
        Ok(Vec::new())
    );
}

#[test]
fn classes_come_from_the_symbols_once_each() {
    let answer = json!([
        {"name": "Util", "kind": 5, "containerName": "com.acme"},
        {"name": "Util", "kind": 5, "containerName": "com.acme"},
        {"name": "Shape", "kind": 11, "containerName": "com.acme.geo"},
        {"name": "helper", "kind": 6, "containerName": "com.acme.Util"},
        {"name": "Top", "kind": 10},
    ]);
    let found = classes_from_symbols(&answer);
    let values: Vec<&Value> = found.iter().map(|d| &d.value).collect();
    assert_eq!(
        values,
        vec![
            &json!("com.acme.Util"),
            &json!("com.acme.geo.Shape"),
            &json!("Top")
        ]
    );
    assert_eq!(found[0].label, "Util");
    assert_eq!(found[0].detail, "com.acme");
}

#[test]
fn a_typed_class_is_a_qualified_name_of_java() {
    let typed = typed_class(" com.acme.Util ").unwrap();
    assert_eq!(typed.label, "Util");
    assert_eq!(typed.value, json!("com.acme.Util"));
    assert!(typed_class("Util").is_some());
    assert!(typed_class("").is_none());
    assert!(typed_class("com..Util").is_none());
    assert!(typed_class("com.1acme").is_none());
    assert!(typed_class("a b").is_none());
}

#[test]
fn the_filter_keeps_the_places_holding_every_word() {
    let list = vec![
        Destination {
            label: "com.acme.util".into(),
            detail: "app".into(),
            value: Value::Null,
        },
        Destination {
            label: "com.acme.io".into(),
            detail: "lib".into(),
            value: Value::Null,
        },
    ];
    assert_eq!(matching(&list, ""), vec![0, 1]);
    assert_eq!(matching(&list, "UTIL"), vec![0]);
    assert_eq!(matching(&list, "acme lib"), vec![1]);
    assert!(matching(&list, "nothing").is_empty());
}

#[test]
fn the_answer_of_the_move_is_its_edit_or_why_not() {
    let edit = json!({"changes": {"file:///p/Foo.java": [{"range": {}, "newText": "x"}]}});
    assert_eq!(edit_from_answer(&json!({"edit": edit})), Ok(edit.clone()));
    let renamed =
        json!({"documentChanges": [{"kind": "rename", "oldUri": URI, "newUri": "file:///n"}]});
    assert!(edit_from_answer(&json!({"edit": renamed})).is_ok());
    assert_eq!(
        edit_from_answer(&json!({"errorMessage": "No way"})),
        Err("No way".to_string())
    );
    assert!(edit_from_answer(&json!({"edit": {"changes": {}}})).is_err());
    assert!(edit_from_answer(&Value::Null).is_err());
}
