use super::*;

#[test]
fn commands_go_where_they_can_be_run() {
    let none = |_: &str| false;
    assert_eq!(
        route(APPLY_WORKSPACE_EDIT, &[json!({})], none),
        Route::ApplyArguments
    );
    assert_eq!(
        route(
            APPLY_REFACTORING,
            &[json!("extractMethod"), json!({})],
            none
        ),
        Route::Refactor("extractMethod".into())
    );
    assert_eq!(
        route(
            APPLY_REFACTORING,
            &[json!("changeSignature"), json!({})],
            none
        ),
        Route::ChangeSignature
    );
    // A move asks where to, in the Move dialog; moving a type to a new file does not.
    for which in ["moveFile", "moveStaticMember", "moveInstanceMethod"] {
        assert_eq!(route(APPLY_REFACTORING, &[json!(which)], none), Route::Move);
    }
    assert_eq!(
        route(APPLY_REFACTORING, &[json!("moveType")], none),
        Route::Unsupported
    );
    assert_eq!(
        route("rust-analyzer.applySourceChange", &[], |c| c
            == "rust-analyzer.applySourceChange"),
        Route::Server
    );
    assert_eq!(route("java.action.rename", &[], none), Route::Unsupported);
}

#[test]
fn a_command_gives_its_name_and_arguments() {
    let command = json!({"title": "Extract", "command": "x.extract", "arguments": [1, "a"]});
    let (name, arguments) = parts(&command).unwrap();
    assert_eq!(name, "x.extract");
    assert_eq!(arguments, vec![json!(1), json!("a")]);
    assert!(parts(&json!({"title": "nothing"})).is_none());
}

#[test]
fn the_signature_of_jdtls_is_read() {
    let info = json!({
        "methodIdentifier": "=demo/src<p{A.java[A~add~I~I",
        "modifier": "public",
        "returnType": "int",
        "methodName": "add",
        "parameters": [
            {"type": "int", "name": "a", "defaultValue": "null", "originalIndex": 0},
            {"type": "int", "name": "b", "defaultValue": "null", "originalIndex": 1},
        ],
        "exceptions": [],
    });
    let signature = java_signature_from_server(&info).unwrap();
    assert_eq!(signature.name, "add");
    assert_eq!(
        signature.parameters[1],
        ("int".into(), "b".into(), "null".into())
    );
    let refused = json!({"errorMessage": "Cannot change the signature here"});
    assert_eq!(
        java_signature_from_server(&refused).unwrap_err(),
        "Cannot change the signature here"
    );
}

#[test]
fn the_new_signature_is_sent_with_the_old_indexes() {
    let signature = JavaSignature {
        method_identifier: "id".into(),
        modifier: "public".into(),
        return_type: "int".into(),
        name: "add".into(),
        parameters: vec![],
        exceptions: json!([]),
    };
    let arguments = change_signature_arguments(
        &signature,
        "sum",
        &[
            (Some(1), "int".into(), "b".into(), String::new()),
            (None, "boolean".into(), "strict".into(), "false".into()),
        ],
    );
    assert_eq!(arguments.len(), 8);
    assert_eq!(arguments[0], json!("id"));
    assert_eq!(arguments[2], json!("sum"));
    assert_eq!(arguments[5][0]["originalIndex"], json!(1));
    assert_eq!(arguments[5][1]["originalIndex"], json!(-1));
    assert_eq!(arguments[5][1]["defaultValue"], json!("false"));
    assert_eq!(arguments[7], json!(false));
}
