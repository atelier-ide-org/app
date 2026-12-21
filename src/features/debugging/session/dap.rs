//! The wire of the Debug Adapter Protocol: JSON messages framed by a `Content-Length` header,
//! and what the model takes from their bodies.

use crate::features::debugging::model::{Breakpoint, Filter, Frame, Scope, Stream, Variable};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
};

/// The next message; none at the end of the stream. What is not a message (the banner some
/// adapters print before they speak) is skipped.
pub fn read_message(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    loop {
        let mut length = None;
        loop {
            let mut line = Vec::new();
            if reader.read_until(b'\n', &mut line)? == 0 {
                return Ok(None);
            }
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            if let Some((name, value)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse::<usize>().ok();
            } else if line.is_empty() && length.is_some() {
                break;
            }
        }
        let length = length.unwrap_or(0);
        if length > 256 * 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "message too large",
            ));
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        if let Ok(message) = serde_json::from_slice::<Value>(&body) {
            return Ok(Some(message));
        }
    }
}

pub fn write_message(writer: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    let mut framed = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    framed.extend(body);
    writer.write_all(&framed)?;
    writer.flush()
}

/// The arguments of the `initialize` request.
pub fn initialize(adapter: &str) -> Value {
    json!({
        "clientID": "atelier",
        "clientName": "Atelier",
        "adapterID": adapter,
        "linesStartAt1": true,
        "columnsStartAt1": true,
        "pathFormat": "path",
        "supportsVariableType": true,
        "supportsRunInTerminalRequest": true,
        "supportsStartDebuggingRequest": true,
    })
}

/// Why a request failed, as the adapter says it; none when it gave no reason.
pub fn error_message(response: &Value) -> Option<String> {
    let error = &response["body"]["error"];
    if let Some(format) = error["format"].as_str().filter(|f| !f.is_empty()) {
        let mut text = format.to_string();
        if let Some(variables) = error["variables"].as_object() {
            for (name, value) in variables {
                let value = value
                    .as_str()
                    .map_or_else(|| value.to_string(), String::from);
                text = text.replace(&format!("{{{name}}}"), &value);
            }
        }
        return Some(text);
    }
    (response["message"].as_str())
        .filter(|m| !m.is_empty())
        .map(String::from)
}

/// The stream of an `output` event; none for what is not shown.
pub fn stream(category: Option<&str>) -> Option<Stream> {
    match category {
        Some("telemetry") => None,
        Some("stdout") => Some(Stream::Stdout),
        Some("stderr") => Some(Stream::Stderr),
        _ => Some(Stream::Console),
    }
}

/// The path of the source of a frame, when it is a file and not a text the adapter keeps.
pub fn source_path(frame: &Value) -> Option<&str> {
    let source = &frame["source"];
    if source["sourceReference"].as_i64().unwrap_or(0) > 0 {
        return None;
    }
    source["path"].as_str().filter(|p| !p.is_empty())
}

/// A frame of a `stackTrace` answer, at the file found for its source.
pub fn frame(value: &Value, path: Option<PathBuf>) -> Frame {
    Frame {
        id: value["id"].as_i64().unwrap_or(0),
        name: text(value, "name"),
        path,
        line: zero_based(&value["line"]),
        column: zero_based(&value["column"]),
    }
}

pub fn scopes(body: &Value) -> Vec<Scope> {
    list(&body["scopes"])
        .iter()
        .map(|scope| Scope {
            name: text(scope, "name"),
            reference: scope["variablesReference"].as_i64().unwrap_or(0),
            expensive: scope["expensive"] == true,
        })
        .collect()
}

pub fn variables(body: &Value) -> Vec<Variable> {
    list(&body["variables"])
        .iter()
        .map(|variable| Variable {
            name: text(variable, "name"),
            value: text(variable, "value"),
            kind: (variable["type"].as_str())
                .filter(|t| !t.is_empty())
                .map(String::from),
            reference: variable["variablesReference"].as_i64().unwrap_or(0),
            expression: (variable["evaluateName"].as_str())
                .filter(|e| !e.is_empty())
                .map(String::from),
        })
        .collect()
}

/// The answer to an `evaluate` of a watch, as a variable named by the expression.
pub fn watched(expression: &str, body: &Value) -> Variable {
    Variable {
        name: expression.to_string(),
        value: text(body, "result"),
        kind: (body["type"].as_str())
            .filter(|t| !t.is_empty())
            .map(String::from),
        reference: body["variablesReference"].as_i64().unwrap_or(0),
        expression: Some(expression.to_string()),
    }
}

/// The exception filters an adapter offers, from its capabilities.
pub fn filters(capabilities: &Value) -> Vec<Filter> {
    list(&capabilities["exceptionBreakpointFilters"])
        .iter()
        .filter_map(|filter| {
            let id = filter["filter"].as_str().filter(|f| !f.is_empty())?;
            let label = filter["label"].as_str().unwrap_or(id);
            Some(Filter {
                id: id.to_string(),
                label: label.to_string(),
                default: filter["default"] == true,
            })
        })
        .collect()
}

/// A breakpoint as `setBreakpoints` takes it: the settings the adapter supports, the others left
/// out. `supports` tells whether the adapter has a capability.
pub fn source_breakpoint(breakpoint: &Breakpoint, supports: &dyn Fn(&str) -> bool) -> Value {
    let mut wire = json!({"line": breakpoint.line + 1});
    let settings = [
        (
            "condition",
            "supportsConditionalBreakpoints",
            &breakpoint.condition,
        ),
        (
            "hitCondition",
            "supportsHitConditionalBreakpoints",
            &breakpoint.hit_condition,
        ),
        ("logMessage", "supportsLogPoints", &breakpoint.log_message),
    ];
    for (name, capability, value) in settings {
        if let Some(value) = value.as_deref().filter(|v| !v.trim().is_empty())
            && supports(capability)
        {
            wire[name] = json!(value);
        }
    }
    wire
}

pub fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// A line or a column of the wire, which counts from 1.
fn zero_based(value: &Value) -> usize {
    (value.as_u64().unwrap_or(0) as usize).saturating_sub(1)
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/session/dap_tests.rs"]
mod tests;
