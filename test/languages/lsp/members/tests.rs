use super::*;

fn jdtls_answer() -> Value {
    json!({
        "type": "Dog",
        "methods": [
            {"bindingKey": "Ljava/lang/Object;.toString()", "name": "toString", "parameters": [],
             "unimplemented": false, "declaringClass": "java.lang.Object", "declaringClassType": "class"},
            {"bindingKey": "LAnimal;.speak(I)", "name": "speak", "parameters": ["int"],
             "unimplemented": true, "declaringClass": "Animal", "declaringClassType": "class"},
            {"bindingKey": "Ljava/lang/Object;.equals(Ljava/lang/Object;)", "name": "equals",
             "parameters": ["Object"], "unimplemented": false, "declaringClass": "java.lang.Object",
             "declaringClassType": "class"},
            {"bindingKey": "LRunnable;.run()", "name": "run", "parameters": [],
             "unimplemented": true, "declaringClass": "Runnable", "declaringClassType": "interface"},
            {"name": null}
        ]
    })
}

#[test]
fn the_methods_of_jdtls_are_read_with_what_declares_them() {
    let methods = java_methods_from_server(&jdtls_answer());
    assert_eq!(methods.len(), 4, "the one without a name is left out");
    assert_eq!(methods[1].label(), "speak(int)");
    assert_eq!(methods[1].declaring, "Animal");
    assert!(methods[1].unimplemented);
    assert_eq!(methods[0].label(), "toString()");
    // Given back as it came, to add it.
    assert_eq!(methods[1].raw["bindingKey"], "LAnimal;.speak(I)");
    assert!(java_methods_from_server(&json!(null)).is_empty());
}

#[test]
fn ctrl_i_lists_the_methods_to_implement_and_ctrl_o_the_others() {
    let names = |kind| -> Vec<String> {
        methods_for(java_methods_from_server(&jdtls_answer()), kind)
            .into_iter()
            .map(|m| m.name)
            .collect()
    };
    assert_eq!(names(Members::Implement), ["speak", "run"]);
    assert_eq!(names(Members::Override), ["toString", "equals"]);
}

#[test]
fn the_methods_are_grouped_by_their_supertype_in_order() {
    let methods = java_methods_from_server(&jdtls_answer());
    assert_eq!(
        groups(&methods),
        vec![
            ("java.lang.Object".to_string(), vec![0, 2]),
            ("Animal".to_string(), vec![1]),
            ("Runnable".to_string(), vec![3]),
        ]
    );
}

#[test]
fn the_actions_of_rust_analyzer_and_tsserver_are_recognized() {
    assert!(wanted_action(
        "Implement missing members",
        Members::Implement
    ));
    assert!(wanted_action(
        "Implement interface 'Shape'",
        Members::Implement
    ));
    assert!(wanted_action(
        "Implement inherited abstract class",
        Members::Implement
    ));
    assert!(wanted_action(
        "Implement default members",
        Members::Override
    ));
    assert!(!wanted_action(
        "Implement default members",
        Members::Implement
    ));
    assert!(!wanted_action(
        "Implement missing members",
        Members::Override
    ));
    assert!(!wanted_action("Extract into function", Members::Implement));
}

fn diagnostic(start: (usize, usize), end: (usize, usize), code: Value) -> ServerDiagnostic {
    ServerDiagnostic {
        start,
        end,
        severity: 1,
        message: String::new(),
        source: "typescript".into(),
        raw: json!({"code": code, "range": {"start": {"line": start.0}}}),
    }
}

#[test]
fn the_error_on_the_class_above_the_caret_goes_with_the_request() {
    let diagnostics = vec![
        // The class before.
        diagnostic((0, 6), (0, 9), json!(2420)),
        // The class of the caret: its name.
        diagnostic((10, 6), (10, 12), json!(2420)),
        diagnostic((10, 6), (10, 12), json!("2515")),
        // Another error, elsewhere.
        diagnostic((11, 2), (11, 5), json!(2304)),
        // At the caret.
        diagnostic((12, 4), (12, 9), json!(2304)),
        // A class after the caret.
        diagnostic((20, 6), (20, 9), json!(2420)),
    ];
    let sent = diagnostics_for(&diagnostics, (12, 6));
    let lines: Vec<(u64, String)> = sent
        .iter()
        .map(|d| {
            (
                d["range"]["start"]["line"].as_u64().unwrap(),
                d["code"].to_string(),
            )
        })
        .collect();
    assert_eq!(
        lines,
        vec![
            (10, "2420".to_string()),
            (10, "\"2515\"".to_string()),
            (12, "2304".to_string()),
        ]
    );
    assert!(diagnostics_for(&diagnostics, (0, 0)).is_empty());
}

#[test]
fn the_request_is_made_at_the_caret() {
    let text = "class A {\n  é\n}\n";
    let offset = text.find('é').unwrap() + 'é'.len_utf8();
    let params = code_action_params("file:///a.ts", text, offset, vec![json!({"code": 1})]);
    assert_eq!(params["textDocument"]["uri"], "file:///a.ts");
    assert_eq!(params["range"]["start"], json!({"line": 1, "character": 3}));
    assert_eq!(params["range"]["start"], params["range"]["end"]);
    assert_eq!(params["context"]["diagnostics"][0]["code"], 1);
}

#[test]
fn the_chosen_methods_are_given_back_as_jdtls_sent_them() {
    let methods = methods_for(
        java_methods_from_server(&jdtls_answer()),
        Members::Implement,
    );
    let context = json!({"textDocument": {"uri": "file:///Dog.java"}});
    let params = add_params(context.clone(), &methods[..1]);
    assert_eq!(params["context"], context);
    assert_eq!(params["overridableMethods"], json!([methods[0].raw]));
}
