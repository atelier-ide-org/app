//! The scripts of the requests, as the HTTP Client of IntelliJ runs them, with Node.js: a
//! response handler (`> {% … %}`) reads the response, tests it and keeps values for the next
//! requests with `client.global.set`; a pre-request script (`< {% … %}`) sets variables of its
//! request with `request.variables.set`.
//!
//! The script runs inside a program of glue ([`glue`]) that gives it `client`, `response` and
//! `request`, then writes what it did as JSON to a file, which [`Report::read`] reads.

use super::parse::Script;
use super::send::Response;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A script that runs longer is stopped.
const TIMEOUT: Duration = Duration::from_secs(10);

/// A test of `client.test`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Test {
    pub name: String,
    pub passed: bool,
    pub message: Option<String>,
}

/// What the scripts of a request did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The global variables after the script, for the next requests.
    pub globals: BTreeMap<String, String>,
    /// The variables `request.variables.set` gave the request.
    pub variables: BTreeMap<String, String>,
    pub tests: Vec<Test>,
    /// What `client.log` wrote.
    pub logs: Vec<String>,
    /// Why the script failed: it threw, it could not run, Node.js is missing.
    pub error: Option<String>,
}

impl Report {
    /// The report of a script that could not run: the globals as they were.
    pub fn failed(globals: &BTreeMap<String, String>, error: String) -> Self {
        Self {
            globals: globals.clone(),
            error: Some(error),
            ..Self::default()
        }
    }

    /// Reads what the glue wrote.
    pub fn read(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let strings = |v: &Value| -> BTreeMap<String, String> {
            v.as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_str().map_or_else(|| v.to_string(), str::to_string),
                    )
                })
                .collect()
        };
        let tests = value["tests"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| Test {
                name: t["name"].as_str().unwrap_or_default().to_string(),
                passed: t["passed"].as_bool().unwrap_or(false),
                message: t["message"].as_str().map(str::to_string),
            })
            .collect();
        Ok(Self {
            globals: strings(&value["globals"]),
            variables: strings(&value["variables"]),
            tests,
            logs: value["logs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| l.as_str().map_or_else(|| l.to_string(), str::to_string))
                .collect(),
            error: value["error"].as_str().map(str::to_string),
        })
    }

    /// The report of the pre-request script, then the one of the response handler.
    pub fn then(self, next: Report) -> Report {
        let mut variables = self.variables;
        variables.extend(next.variables);
        Report {
            globals: next.globals,
            variables,
            tests: [self.tests, next.tests].concat(),
            logs: [self.logs, next.logs].concat(),
            error: self.error.or(next.error),
        }
    }

    /// The tests that failed, and all of them.
    pub fn score(&self) -> (usize, usize) {
        let failed = self.tests.iter().filter(|t| !t.passed).count();
        (failed, self.tests.len())
    }

    /// The report as the Tests tab shows it.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for test in &self.tests {
            let mark = if test.passed { "✓" } else { "✗" };
            out.push_str(&format!("{mark} {}", test.name));
            if let Some(message) = &test.message {
                out.push_str(&format!(": {message}"));
            }
            out.push('\n');
        }
        if let Some(error) = &self.error {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(error);
            out.push('\n');
        }
        if !self.logs.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            for log in &self.logs {
                out.push_str(log);
                out.push('\n');
            }
        }
        out
    }
}

/// What a script is given: the response for a handler, the variables of the request for a
/// pre-request script, and the globals.
pub fn context(
    response: Option<&Response>,
    variables: &BTreeMap<String, String>,
    globals: &BTreeMap<String, String>,
    out: &Path,
) -> Value {
    let response = response.map(|r| {
        let content_type = r.content_type().to_string();
        let json = content_type.to_ascii_lowercase().contains("json")
            || serde_json::from_slice::<Value>(&r.body)
                .is_ok_and(|v| v.is_object() || v.is_array());
        let body = match super::send::is_binary(&r.body) {
            true => String::new(),
            false => String::from_utf8_lossy(&r.body).into_owned(),
        };
        json!({
            "status": r.status,
            "headers": r.headers.iter().map(|(n, v)| [n, v]).collect::<Vec<_>>(),
            "body": body,
            "json": json,
            "contentType": content_type,
        })
    });
    json!({
        "response": response,
        "variables": variables,
        "globals": globals,
        "out": out.to_string_lossy(),
    })
}

/// The program Node.js runs: the objects of the HTTP Client of IntelliJ, the script in a function,
/// then what it did written to `context.out`.
pub fn glue(code: &str, context: &Value) -> String {
    format!(
        r#"const __ctx = {context};
const __out = {{ globals: Object.assign({{}}, __ctx.globals), variables: {{}}, tests: [], logs: [], error: null }};
const __text = v => {{
  if (typeof v === "string") return v;
  try {{ const s = JSON.stringify(v); return s === undefined ? String(v) : s; }} catch (e) {{ return String(v); }}
}};
const __message = e => (e && e.message !== undefined ? String(e.message) : String(e));
const client = {{
  global: {{
    set(name, value) {{ __out.globals[String(name)] = __text(value); }},
    get(name) {{ const v = __out.globals[String(name)]; return v === undefined ? null : v; }},
    clear(name) {{ delete __out.globals[String(name)]; }},
    clearAll() {{ for (const k of Object.keys(__out.globals)) delete __out.globals[k]; }},
    isEmpty() {{ return Object.keys(__out.globals).length === 0; }},
  }},
  log(...args) {{ __out.logs.push(args.map(__text).join(" ")); }},
  test(name, fn) {{
    try {{ fn(); __out.tests.push({{ name: String(name), passed: true, message: null }}); }}
    catch (e) {{ __out.tests.push({{ name: String(name), passed: false, message: __message(e) }}); }}
  }},
  assert(condition, message) {{
    if (!condition) throw new Error(message === undefined ? "Assertion failed" : String(message));
  }},
}};
const response = __ctx.response && (() => {{
  const r = __ctx.response;
  const all = name => r.headers.filter(h => h[0].toLowerCase() === String(name).toLowerCase()).map(h => h[1]);
  let body = r.body;
  if (r.json) {{ try {{ body = JSON.parse(r.body); }} catch (e) {{}} }}
  const [mimeType, ...rest] = r.contentType.split(";").map(s => s.trim());
  const charset = (rest.find(p => p.toLowerCase().startsWith("charset=")) || "").slice(8) || null;
  return {{
    status: r.status,
    body,
    headers: {{ valueOf: n => (all(n)[0] === undefined ? null : all(n)[0]), valuesOf: all, all: r.headers }},
    contentType: {{ mimeType: mimeType || null, charset, toString: () => r.contentType }},
  }};
}})();
const request = {{
  variables: {{
    set(name, value) {{ __out.variables[String(name)] = __text(value); }},
    get(name) {{
      const n = String(name);
      if (__out.variables[n] !== undefined) return __out.variables[n];
      return __ctx.variables[n] === undefined ? null : __ctx.variables[n];
    }},
  }},
  environment: {{ get(name) {{ const v = __ctx.variables[String(name)]; return v === undefined ? null : v; }} }},
}};
try {{
  (function () {{
{code}
  }})();
}} catch (e) {{
  __out.error = e && e.stack ? String(e.stack) : __message(e);
}}
require("fs").writeFileSync(__ctx.out, JSON.stringify(__out));
"#
    )
}

/// The code of a script: as written, or read from its file next to the `.http` file.
pub fn code(script: &Script, dir: &Path) -> Result<String, String> {
    match script {
        Script::Inline(code) => Ok(code.clone()),
        Script::File(file) => std::fs::read_to_string(dir.join(file))
            .map_err(|e| trf!("http.script_unreadable", file = file, error = e)),
    }
}

/// The Node.js of the project (Runtimes plugin), else the one of the PATH.
pub fn node(root: &Path) -> Option<PathBuf> {
    use crate::plugins::builtins::runtimes::install;
    install::program(root, install::Kind::Node)
        .or_else(|| crate::features::coverage::wrap::installed("node"))
}

/// Runs a script with Node.js in `dir`; what it did, or why it could not run.
pub fn run(
    node: Option<&Path>,
    script: &Script,
    dir: &Path,
    response: Option<&Response>,
    variables: &BTreeMap<String, String>,
    globals: &BTreeMap<String, String>,
) -> Report {
    let Some(node) = node else {
        return Report::failed(globals, tr!("http.no_node").into());
    };
    let code = match code(script, dir) {
        Ok(code) => code,
        Err(error) => return Report::failed(globals, error),
    };
    let stamp = format!(
        "{}-{}",
        std::process::id(),
        super::parse::uuid().replace('-', "")
    );
    let temp = std::env::temp_dir();
    let program = temp.join(format!("atelier-http-{stamp}.js"));
    let out = temp.join(format!("atelier-http-{stamp}.json"));
    let errors = temp.join(format!("atelier-http-{stamp}.err"));
    let context = context(response, variables, globals, &out);
    let report = execute(node, &program, &glue(&code, &context), &out, &errors, dir)
        .unwrap_or_else(|error| Report::failed(globals, error));
    for file in [&program, &out, &errors] {
        let _ = std::fs::remove_file(file);
    }
    report
}

fn execute(
    node: &Path,
    program: &Path,
    source: &str,
    out: &Path,
    errors: &Path,
    dir: &Path,
) -> Result<Report, String> {
    std::fs::write(program, source).map_err(|e| e.to_string())?;
    let stderr = std::fs::File::create(errors).map_err(|e| e.to_string())?;
    let mut command = std::process::Command::new(node);
    command
        .arg(program)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(_) => break,
            None if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(trf!("http.script_timed_out", seconds = TIMEOUT.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    match std::fs::read_to_string(out) {
        Ok(text) => Report::read(&text),
        // It did not get to the end: a syntax error, which Node.js wrote.
        Err(_) => {
            let text = std::fs::read_to_string(errors).unwrap_or_default();
            match text.trim() {
                "" => Err(tr!("http.script_failed").into()),
                text => Err(text.to_string()),
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/http/script/tests.rs"]
mod tests;
