//! Move (F6) for Java, made by jdtls: a class to another package (`moveResource`), a static
//! member to another class (`moveStaticMember`), an instance method to the type of one of its
//! fields or parameters (`moveInstanceMethod`).
//!
//! jdtls offers them as code actions (`java.action.applyRefactoringCommand` with `moveFile`,
//! `moveStaticMember` or `moveInstanceMethod`, then the `CodeActionParams` and what it knows of the
//! element). The places it can go are asked with `java/getMoveDestinations`
//! (`{moveKind, sourceUris, params}` → `{destinations, errorMessage}`), except for a static member:
//! its class is searched with `workspace/symbol`, or typed. The move is asked with `java/move`
//! (`{moveKind, sourceUris, params, destination, updateReferences}` → `RefactorWorkspaceEdit`
//! `{edit, command, errorMessage}`); its edit comes to the window like the ones the server sends.
//!
//! The functions at the top only build and read the messages.

use crate::languages::{Oneshot, lsp::Client};
use serde_json::{Value, json};
use std::sync::Arc;

/// What is moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKind {
    /// A compilation unit (its class) to another package.
    Resource,
    StaticMember,
    InstanceMethod,
}

impl MoveKind {
    /// The `moveKind` of jdtls.
    pub fn id(self) -> &'static str {
        match self {
            Self::Resource => "moveResource",
            Self::StaticMember => "moveStaticMember",
            Self::InstanceMethod => "moveInstanceMethod",
        }
    }

    /// The move of a refactoring of `java.action.applyRefactoringCommand`.
    pub fn of_command(which: &str) -> Option<Self> {
        match which {
            "moveFile" => Some(Self::Resource),
            "moveStaticMember" => Some(Self::StaticMember),
            "moveInstanceMethod" => Some(Self::InstanceMethod),
            _ => None,
        }
    }

    /// Whether jdtls lists where it can go; a static member goes to a class searched for.
    pub fn lists_destinations(self) -> bool {
        self != Self::StaticMember
    }
}

/// A move to ask jdtls for.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveRequest {
    pub kind: MoveKind,
    pub source_uris: Vec<String>,
    /// The `CodeActionParams` the action was offered for; null for a file.
    pub params: Value,
    /// What is moved, for the title of the dialog.
    pub name: String,
}

/// The last part of an address: the name of the file.
fn file_name(uri: &str) -> String {
    uri.rsplit('/').next().unwrap_or(uri).to_string()
}

/// The move of a code action of jdtls, from the arguments of its command: the name of the
/// refactoring, the `CodeActionParams`, and what jdtls says of the element (`uri` of a file,
/// `displayName`).
pub fn request_from_arguments(arguments: &[Value]) -> Option<MoveRequest> {
    let kind = MoveKind::of_command(arguments.first()?.as_str()?)?;
    let params = arguments.get(1).cloned().unwrap_or(Value::Null);
    let info = arguments.get(2).cloned().unwrap_or(Value::Null);
    let document = params["textDocument"]["uri"].as_str();
    let uri = match kind {
        MoveKind::Resource => info["uri"].as_str().or(document),
        _ => document,
    }?
    .to_string();
    let name = info["displayName"]
        .as_str()
        .filter(|n| !n.is_empty())
        .map_or_else(|| file_name(&uri), str::to_string);
    Some(MoveRequest {
        kind,
        source_uris: vec![uri],
        // jdtls reads no parameters for a file: it moves the whole of it.
        params: if kind == MoveKind::Resource {
            Value::Null
        } else {
            params
        },
        name,
    })
}

/// The move of the class of a file, when jdtls offered no move at the caret.
pub fn resource_request(uri: &str) -> MoveRequest {
    MoveRequest {
        kind: MoveKind::Resource,
        source_uris: vec![uri.to_string()],
        params: Value::Null,
        name: file_name(uri),
    }
}

/// The parameters of `java/getMoveDestinations`.
pub fn destinations_params(request: &MoveRequest) -> Value {
    json!({
        "moveKind": request.kind.id(),
        "sourceUris": request.source_uris,
        "params": request.params,
    })
}

/// The parameters of `java/move`.
pub fn move_params(request: &MoveRequest, destination: &Value, update_references: bool) -> Value {
    json!({
        "moveKind": request.kind.id(),
        "sourceUris": request.source_uris,
        "params": request.params,
        "destination": destination,
        "updateReferences": update_references,
    })
}

/// A place something can be moved to: what the list shows, and what is sent back to jdtls.
#[derive(Clone, Debug, PartialEq)]
pub struct Destination {
    pub label: String,
    pub detail: String,
    pub value: Value,
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or("").trim().to_string()
}

/// The places of the answer of `java/getMoveDestinations`; the error of jdtls when it gives one.
/// The package the file is in already is left out.
pub fn destinations_from_server(
    kind: MoveKind,
    result: &Value,
) -> Result<Vec<Destination>, String> {
    if let Some(message) = result["errorMessage"].as_str().filter(|m| !m.is_empty()) {
        return Err(message.to_string());
    }
    let list = result["destinations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok(list
        .into_iter()
        .filter_map(|value| {
            let (label, detail) = match kind {
                MoveKind::Resource => {
                    if value["isParentOfSelectedFile"].as_bool() == Some(true) {
                        return None;
                    }
                    let name = text(&value, "displayName");
                    let label =
                        if value["isDefaultPackage"].as_bool() == Some(true) || name.is_empty() {
                            tr!("move_default_package").to_string()
                        } else {
                            name
                        };
                    (label, text(&value, "project"))
                }
                MoveKind::InstanceMethod => {
                    let name = text(&value, "name");
                    let kind = text(&value, "type");
                    let label = format!("{kind} {name}").trim().to_string();
                    let detail = if value["isField"].as_bool() == Some(true) {
                        tr!("move_field")
                    } else {
                        tr!("move_parameter")
                    };
                    (label, detail.to_string())
                }
                MoveKind::StaticMember => {
                    let label = value
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| text(&value, "displayName"));
                    (label, String::new())
                }
            };
            (!label.is_empty()).then_some(Destination {
                label,
                detail,
                value,
            })
        })
        .collect())
}

/// Symbol kinds of the protocol that a static member can go to: class, enum, interface.
const CLASS_KINDS: [u64; 3] = [5, 10, 11];

/// The classes of the answer of `workspace/symbol`, for a static member: each sent as its
/// fully qualified name.
pub fn classes_from_symbols(result: &Value) -> Vec<Destination> {
    let mut out: Vec<Destination> = Vec::new();
    for symbol in result.as_array().into_iter().flatten() {
        if !symbol["kind"]
            .as_u64()
            .is_some_and(|k| CLASS_KINDS.contains(&k))
        {
            continue;
        }
        let name = text(symbol, "name");
        if name.is_empty() {
            continue;
        }
        let container = text(symbol, "containerName");
        let qualified = if container.is_empty() {
            name.clone()
        } else {
            format!("{container}.{name}")
        };
        if out.iter().any(|d| d.value == json!(qualified)) {
            continue;
        }
        out.push(Destination {
            label: name,
            detail: container,
            value: json!(qualified),
        });
    }
    out
}

/// A class typed in the filter, when it is a name of Java (`com.acme.Util`): the static member
/// goes there even when the search does not find it.
pub fn typed_class(typed: &str) -> Option<Destination> {
    let typed = typed.trim();
    let part = |p: &str| {
        p.chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
            && p.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    };
    (!typed.is_empty() && typed.split('.').all(part)).then(|| Destination {
        label: typed.rsplit('.').next().unwrap_or(typed).to_string(),
        detail: typed.to_string(),
        value: json!(typed),
    })
}

/// The indexes of the places whose name or detail holds every word of the filter, ignoring case.
pub fn matching(destinations: &[Destination], filter: &str) -> Vec<usize> {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    destinations
        .iter()
        .enumerate()
        .filter(|(_, d)| {
            let hay = format!("{} {}", d.label, d.detail).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The edit of the answer of `java/move` (a `RefactorWorkspaceEdit`), or why there is none.
pub fn edit_from_answer(result: &Value) -> Result<Value, String> {
    if let Some(message) = result["errorMessage"].as_str().filter(|m| !m.is_empty()) {
        return Err(message.to_string());
    }
    let edit = &result["edit"];
    let empty = edit["changes"].as_object().is_none_or(|c| c.is_empty())
        && edit["documentChanges"]
            .as_array()
            .is_none_or(|c| c.is_empty());
    if !edit.is_object() || empty {
        return Err(tr!("lsp.no_changes").into());
    }
    Ok(edit.clone())
}

fn message_of(error: &Value) -> String {
    error["message"]
        .as_str()
        .map_or_else(|| error.to_string(), str::to_string)
}

// ---- The requests ---------------------------------------------------------------------------

/// Asks jdtls where the element can go.
pub fn destinations(
    client: &Arc<Client>,
    request: &MoveRequest,
) -> Oneshot<Result<Vec<Destination>, String>> {
    let answer = Oneshot::pending();
    let slot = answer.clone();
    let kind = request.kind;
    client.request(
        "java/getMoveDestinations",
        destinations_params(request),
        move |result| {
            slot.fulfill(match result {
                Ok(result) => destinations_from_server(kind, &result),
                Err(error) => Err(message_of(&error)),
            });
        },
    );
    answer
}

/// Searches the classes whose name holds `query`, for a static member.
pub fn classes(client: &Arc<Client>, query: &str) -> Oneshot<Vec<Destination>> {
    let answer = Oneshot::pending();
    let slot = answer.clone();
    client.request("workspace/symbol", json!({"query": query}), move |result| {
        slot.fulfill(result.map(|r| classes_from_symbols(&r)).unwrap_or_default());
    });
    answer
}

/// Asks jdtls for the move; its edit goes to the window, applied like the ones the server sends.
pub fn run(
    client: &Arc<Client>,
    request: &MoveRequest,
    destination: &Value,
    update_references: bool,
) -> Oneshot<Result<(), String>> {
    let answer = Oneshot::pending();
    let slot = answer.clone();
    let weak = Arc::downgrade(client);
    let label = tr!("refactor_move").trim_end_matches('…').to_string();
    client.request(
        "java/move",
        move_params(request, destination, update_references),
        move |result| {
            slot.fulfill(match result {
                Ok(result) => edit_from_answer(&result).map(|edit| {
                    if let Some(client) = weak.upgrade() {
                        client.queue_edit(Some(label), edit);
                    }
                    if let Some(next) = result["command"]["command"].as_str() {
                        eprintln!("lsp: {next} after a move is not supported, skipped");
                    }
                }),
                Err(error) => Err(message_of(&error)),
            });
        },
    );
    answer
}

#[cfg(test)]
#[path = "../../../test/languages/lsp/moving/tests.rs"]
mod tests;
