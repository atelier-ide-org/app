//! The commands of the code actions of a language server. Most are run by the server
//! (`workspace/executeCommand`), which then sends the changes they make as
//! `workspace/applyEdit` requests. Some are meant for the client: jdtls gives
//! `java.apply.workspaceEdit` (a change to make), and `java.action.applyRefactoringCommand`
//! (a refactoring whose changes are asked with `java/getRefactorEdit`, after a dialog for some).
//! The ones that need a dialog the IDE does not have are left out.

use crate::languages::{Oneshot, lsp::Client};
use serde_json::{Value, json};
use std::sync::Arc;

/// A command of jdtls carrying the changes to make, as its arguments.
pub const APPLY_WORKSPACE_EDIT: &str = "java.apply.workspaceEdit";
/// A refactoring of jdtls: its name and the `CodeActionParams` it was offered for.
pub const APPLY_REFACTORING: &str = "java.action.applyRefactoringCommand";
/// The refactoring of [`APPLY_REFACTORING`] that changes the signature of a method.
pub const CHANGE_SIGNATURE: &str = "changeSignature";

/// The refactorings of [`APPLY_REFACTORING`] that jdtls makes without asking anything more when
/// the selection says what to work on.
const WITHOUT_INPUT: [&str; 14] = [
    "assignField",
    "assignVariable",
    "convertAnonymousClassToNestedCommand",
    "convertVariableToField",
    "extractConstant",
    "extractField",
    "extractMethod",
    "extractVariable",
    "extractVariableAllOccurrence",
    "inlineConstant",
    "inlineLocalVariable",
    "inlineMethod",
    "introduceParameter",
    "invertVariable",
];

/// The formatting options jdtls wants with a refactoring.
pub fn formatting_options() -> Value {
    json!({"tabSize": 4, "insertSpaces": true})
}

/// The name of a command (`{"command": "…"}`, the protocol's `Command`) and its arguments.
pub fn parts(command: &Value) -> Option<(&str, Vec<Value>)> {
    let name = command["command"].as_str()?;
    let arguments = command["arguments"].as_array().cloned().unwrap_or_default();
    Some((name, arguments))
}

/// What the IDE does with a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    /// The changes are in the arguments.
    ApplyArguments,
    /// A refactoring of jdtls, asked with `java/getRefactorEdit`.
    Refactor(String),
    /// The Change Signature dialog of the IDE, then `java/getRefactorEdit`.
    ChangeSignature,
    /// The Move dialog of the IDE, then `java/move` (see [`super::moving`]).
    Move,
    /// Run by the server.
    Server,
    /// A command for a client with a dialog the IDE does not have.
    Unsupported,
}

/// How a command is run. `runs` says whether the server runs a command by itself.
pub fn route(name: &str, arguments: &[Value], runs: impl Fn(&str) -> bool) -> Route {
    match name {
        APPLY_WORKSPACE_EDIT => Route::ApplyArguments,
        APPLY_REFACTORING => match arguments.first().and_then(Value::as_str) {
            Some(CHANGE_SIGNATURE) => Route::ChangeSignature,
            Some(which) if super::moving::MoveKind::of_command(which).is_some() => Route::Move,
            Some(which) if WITHOUT_INPUT.contains(&which) => Route::Refactor(which.to_string()),
            _ => Route::Unsupported,
        },
        _ if runs(name) => Route::Server,
        // A command for the client (`java.action.*`, `editor.action.*`…).
        _ => Route::Unsupported,
    }
}

/// Asks jdtls for the changes of one of its refactorings; they go to the window like the ones
/// the server sends. The error is the message of the server.
pub fn refactor_edit(
    client: &Arc<Client>,
    which: &str,
    context: Value,
    arguments: Vec<Value>,
) -> Oneshot<Result<(), String>> {
    let answer = Oneshot::pending();
    let slot = answer.clone();
    let params = json!({
        "command": which,
        "context": context,
        "options": formatting_options(),
        "commandArguments": arguments,
    });
    let weak = Arc::downgrade(client);
    let label = which.to_string();
    client.request("java/getRefactorEdit", params, move |result| {
        slot.fulfill(match result {
            Ok(result) => {
                if let Some(message) = result["errorMessage"].as_str() {
                    Err(message.to_string())
                } else if result["edit"].is_object() {
                    if let Some(client) = weak.upgrade() {
                        client.queue_edit(Some(label.clone()), result["edit"].clone());
                    }
                    // The command after it renames what was extracted, in a dialog: left out.
                    if let Some(next) = result["command"]["command"].as_str() {
                        eprintln!("lsp: {next} after {label} is not supported, skipped");
                    }
                    Ok(())
                } else {
                    Err(tr!("lsp.no_changes").into())
                }
            }
            Err(error) => Err(message_of(&error)),
        });
    });
    answer
}

fn message_of(error: &Value) -> String {
    error["message"]
        .as_str()
        .map_or_else(|| error.to_string(), str::to_string)
}

/// Runs the command of a code action. Its changes come to the window as `workspace/applyEdit`
/// requests or queued edits; the answer says whether it ran.
pub fn run(client: &Arc<Client>, command: &Value) -> Oneshot<Result<(), String>> {
    let Some((name, arguments)) = parts(command) else {
        return Oneshot::ready(Err(tr!("lsp.no_changes").into()));
    };
    match route(name, &arguments, |c| client.runs(c)) {
        Route::ApplyArguments => {
            for edit in arguments.into_iter().filter(Value::is_object) {
                client.queue_edit(command["title"].as_str().map(str::to_string), edit);
            }
            Oneshot::ready(Ok(()))
        }
        Route::Refactor(which) => {
            let context = arguments.get(1).cloned().unwrap_or(Value::Null);
            let rest = arguments
                .get(2..)
                .map(<[Value]>::to_vec)
                .unwrap_or_default();
            refactor_edit(client, &which, context, rest)
        }
        Route::Server => {
            let answer = Oneshot::pending();
            let slot = answer.clone();
            client.execute(name, json!(arguments), move |result| {
                slot.fulfill(result.map(|_| ()).map_err(|e| message_of(&e)));
            });
            answer
        }
        Route::ChangeSignature | Route::Move | Route::Unsupported => {
            eprintln!("lsp: the command {name} needs a dialog of the client, skipped");
            Oneshot::ready(Err(trf!("lsp.command_not_supported", command = name)))
        }
    }
}

/// The signature of a method as jdtls gives it for Change Signature (`java/getChangeSignatureInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaSignature {
    pub method_identifier: String,
    pub modifier: String,
    pub return_type: String,
    pub name: String,
    /// Type, name and default value of each parameter.
    pub parameters: Vec<(String, String, String)>,
    /// The exceptions, as jdtls gave them: given back as they are.
    pub exceptions: Value,
}

pub fn java_signature_from_server(result: &Value) -> Result<JavaSignature, String> {
    if let Some(message) = result["errorMessage"].as_str().filter(|m| !m.is_empty()) {
        return Err(message.to_string());
    }
    let text = |key: &str| result[key].as_str().unwrap_or("").to_string();
    let parameters = result["parameters"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|p| {
                    (
                        p["type"].as_str().unwrap_or("").to_string(),
                        p["name"].as_str().unwrap_or("").to_string(),
                        p["defaultValue"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let method_identifier = text("methodIdentifier");
    if method_identifier.is_empty() {
        return Err(tr!("lsp.no_changes").into());
    }
    Ok(JavaSignature {
        method_identifier,
        modifier: text("modifier"),
        return_type: text("returnType"),
        name: text("methodName"),
        parameters,
        exceptions: if result["exceptions"].is_array() {
            result["exceptions"].clone()
        } else {
            json!([])
        },
    })
}

/// Asks jdtls for the signature of the method a Change Signature action was offered for.
pub fn java_signature(
    client: &Arc<Client>,
    context: Value,
) -> Oneshot<Result<JavaSignature, String>> {
    let answer = Oneshot::pending();
    let slot = answer.clone();
    client.request("java/getChangeSignatureInfo", context, move |result| {
        slot.fulfill(match result {
            Ok(result) => java_signature_from_server(&result),
            Err(error) => Err(message_of(&error)),
        });
    });
    answer
}

/// The `commandArguments` of the change of a signature: the parameters in their new order, each
/// with the index it had (-1 for a new one) and the value the calls give it.
pub fn change_signature_arguments(
    signature: &JavaSignature,
    name: &str,
    parameters: &[(Option<usize>, String, String, String)],
) -> Vec<Value> {
    let parameters: Vec<Value> = parameters
        .iter()
        .map(|(origin, kind, name, default)| {
            json!({
                "type": kind,
                "name": name,
                "defaultValue": default,
                "originalIndex": origin.map_or(-1, |i| i as i64),
            })
        })
        .collect();
    vec![
        json!(signature.method_identifier),
        json!(false),
        json!(name),
        json!(signature.modifier),
        json!(signature.return_type),
        json!(parameters),
        signature.exceptions.clone(),
        json!(false),
    ]
}

#[cfg(test)]
#[path = "../../../test/languages/lsp/commands/tests.rs"]
mod tests;
