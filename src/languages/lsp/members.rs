//! Override Methods (Ctrl+O) and Implement Methods (Ctrl+I), as the language servers offer them.
//!
//! jdtls lists the methods of the supertypes (`java/listOverridableMethods`) and writes the ones
//! chosen (`java/addOverridableMethods`): the IDE shows the list. The other servers only have a
//! code action that writes them all: rust-analyzer ("Implement missing members", "Implement
//! default members") and tsserver ("Implement interface 'I'", "Implement inherited abstract
//! class", given for an error on the class).

use crate::languages::{
    Oneshot,
    lsp::{
        Client, ServerDiagnostic,
        extras::{Refactoring, refactorings_from_server},
        normalize_uri, to_position,
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

/// Which methods: those a subclass may override, or those it must implement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Members {
    Override,
    Implement,
}

/// A method of a supertype, as jdtls gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    pub name: String,
    /// The types of the parameters.
    pub parameters: Vec<String>,
    /// The supertype that declares it.
    pub declaring: String,
    /// Abstract, or of an interface, and not implemented yet.
    pub unimplemented: bool,
    /// The method as the server sent it, given back to add it.
    pub raw: Value,
}

impl Method {
    /// `name(int, String)`.
    pub fn label(&self) -> String {
        format!("{}({})", self.name, self.parameters.join(", "))
    }
}

/// The methods of a `java/listOverridableMethods` answer.
pub fn java_methods_from_server(result: &Value) -> Vec<Method> {
    let Some(methods) = result["methods"].as_array() else {
        return Vec::new();
    };
    methods
        .iter()
        .filter_map(|m| {
            Some(Method {
                name: m["name"].as_str()?.to_string(),
                parameters: m["parameters"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .filter_map(|p| p.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default(),
                declaring: m["declaringClass"].as_str().unwrap_or("").to_string(),
                unimplemented: m["unimplemented"].as_bool().unwrap_or(false),
                raw: m.clone(),
            })
        })
        .collect()
}

/// The methods of the list that `kind` is for: the ones to implement for Ctrl+I, the others
/// for Ctrl+O.
pub fn methods_for(methods: Vec<Method>, kind: Members) -> Vec<Method> {
    methods
        .into_iter()
        .filter(|m| m.unimplemented == (kind == Members::Implement))
        .collect()
}

/// The indexes of the methods by the supertype that declares them, the supertypes in the order
/// they come in.
pub fn groups(methods: &[Method]) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, method) in methods.iter().enumerate() {
        match out.iter_mut().find(|(name, _)| *name == method.declaring) {
            Some((_, list)) => list.push(i),
            None => out.push((method.declaring.clone(), vec![i])),
        }
    }
    out
}

/// Whether the code action of this title writes the methods `kind` is for.
pub fn wanted_action(title: &str, kind: Members) -> bool {
    let title = title.to_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| title.starts_with(p));
    match kind {
        Members::Implement => starts(&[
            // rust-analyzer.
            "implement missing members",
            // tsserver.
            "implement interface",
            "implement inherited abstract class",
        ]),
        Members::Override => starts(&["implement default members"]),
    }
}

/// The codes of the errors of tsserver on a class that misses members of its supertypes.
const MISSING_MEMBERS: [u64; 8] = [2420, 2515, 2653, 2654, 2655, 2656, 2720, 18052];

fn code_of(diagnostic: &Value) -> Option<u64> {
    let code = &diagnostic["code"];
    code.as_u64()
        .or_else(|| code.as_str().and_then(|c| c.parse().ok()))
}

/// The diagnostics to send with the code action request: those at the caret, and the error of
/// a missing member closest above it (on the name of the class the caret is in, most likely).
pub fn diagnostics_for(diagnostics: &[ServerDiagnostic], caret: (usize, usize)) -> Vec<Value> {
    let closest = diagnostics
        .iter()
        .filter(|d| {
            d.start <= caret && code_of(&d.raw).is_some_and(|c| MISSING_MEMBERS.contains(&c))
        })
        .map(|d| d.start)
        .max();
    diagnostics
        .iter()
        .filter(|d| {
            (d.start <= caret && caret <= d.end)
                || (Some(d.start) == closest
                    && code_of(&d.raw).is_some_and(|c| MISSING_MEMBERS.contains(&c)))
        })
        .map(|d| d.raw.clone())
        .collect()
}

/// The `CodeActionParams` of the caret.
pub fn code_action_params(uri: &str, text: &str, offset: usize, diagnostics: Vec<Value>) -> Value {
    let (line, character) = to_position(text, offset);
    let here = json!({"line": line, "character": character});
    json!({
        "textDocument": {"uri": uri},
        "range": {"start": here, "end": here},
        "context": {"diagnostics": diagnostics, "triggerKind": 1},
    })
}

/// The parameters of `java/addOverridableMethods`.
pub fn add_params(context: Value, methods: &[Method]) -> Value {
    json!({
        "context": context,
        "overridableMethods": methods.iter().map(|m| m.raw.clone()).collect::<Vec<_>>(),
    })
}

fn message_of(error: &Value) -> String {
    error["message"]
        .as_str()
        .map_or_else(|| error.to_string(), str::to_string)
}

/// Asks jdtls for the methods of the supertypes of the type at `context`.
pub fn java_list(client: &Arc<Client>, context: Value) -> Oneshot<Result<Vec<Method>, String>> {
    let answer = Oneshot::pending();
    let slot = answer.clone();
    client.request("java/listOverridableMethods", context, move |result| {
        slot.fulfill(match result {
            Ok(result) => Ok(java_methods_from_server(&result)),
            Err(error) => Err(message_of(&error)),
        });
    });
    answer
}

/// Asks jdtls to write the methods; its changes go to the window like the ones the server sends.
pub fn java_add(
    client: &Arc<Client>,
    context: Value,
    methods: &[Method],
    label: &str,
) -> Oneshot<Result<(), String>> {
    let answer = Oneshot::pending();
    let slot = answer.clone();
    let weak = Arc::downgrade(client);
    let label = label.to_string();
    client.request(
        "java/addOverridableMethods",
        add_params(context, methods),
        move |result| {
            slot.fulfill(match result {
                Ok(edit) if edit.is_object() => {
                    if let Some(client) = weak.upgrade() {
                        client.queue_edit(Some(label), edit);
                    }
                    Ok(())
                }
                Ok(_) => Err(tr!("lsp.no_changes").into()),
                Err(error) => Err(message_of(&error)),
            });
        },
    );
    answer
}

/// The code actions at the caret that write the methods `kind` is for.
pub fn actions(
    client: &Arc<Client>,
    uri: &str,
    text: &str,
    offset: usize,
    kind: Members,
) -> Oneshot<Vec<Refactoring>> {
    let (found, _) = client.diagnostics(&normalize_uri(uri));
    let diagnostics = diagnostics_for(&found, to_position(text, offset));
    let params = code_action_params(uri, text, offset, diagnostics);
    let answer = Oneshot::pending();
    let slot = answer.clone();
    let (snapshot, uri) = (text.to_string(), uri.to_string());
    client.request("textDocument/codeAction", params, move |result| {
        slot.fulfill(
            result
                .map(|r| {
                    refactorings_from_server(&r, &uri, &snapshot)
                        .into_iter()
                        .filter(|a| wanted_action(&a.title, kind))
                        .collect()
                })
                .unwrap_or_default(),
        )
    });
    answer
}

#[cfg(test)]
#[path = "../../../test/languages/lsp/members/tests.rs"]
mod tests;
