//! The samples of Java Flight Recorder, as `jfr print --events jdk.ExecutionSample --json`
//! prints them: each event has the stack of a thread, its innermost frame first.

use super::profile::{Frame, Profile, Unit};
use serde_json::Value;

/// Whether a document is a recording printed by `jfr print --json`.
pub fn is_jfr(value: &Value) -> bool {
    value["recording"]["events"].is_array()
}

/// Reads the samples of the threads that ran (`jdk.ExecutionSample`), one sample each. A
/// function is its class and its method (`com.acme.Calc.add`).
pub fn read(value: &Value) -> Result<Profile, String> {
    let mut profile = Profile::default();
    profile.unit = Unit::Samples;
    let events = value["recording"]["events"].as_array().ok_or("events")?;
    for event in events {
        if event["type"].as_str() != Some("jdk.ExecutionSample") {
            continue;
        }
        let frames = event["values"]["stackTrace"]["frames"].as_array();
        let mut stack: Vec<usize> = Vec::new();
        for frame in frames.into_iter().flatten().rev() {
            let method = &frame["method"];
            let class = method["type"]["name"].as_str().unwrap_or("?");
            let name = method["name"].as_str().unwrap_or("?");
            stack.push(profile.frame(Frame {
                name: format!("{}.{name}", class.replace('/', ".")),
                ..Frame::default()
            }));
        }
        if !stack.is_empty() {
            profile.add(&stack, 1.0);
        }
    }
    Ok(profile)
}

#[cfg(test)]
#[path = "../../../test/features/profiler/jfr_tests.rs"]
mod tests;
