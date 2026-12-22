//! A CPU profile as a call tree: each node a function called from the path of its parents, with
//! the time spent in it (self) and under it (total). Read from the `.cpuprofile` of Node.js
//! (`--cpu-prof`), from the speedscope format (py-spy, dotnet-trace, and many other profilers),
//! from the text of `go tool pprof -raw` and from the samples of Java Flight Recorder.

use serde_json::Value;
use std::collections::HashMap;

/// A function of the profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Frame {
    pub name: String,
    /// Its file, as the profiler names it (a path or a `file://` address).
    pub file: Option<String>,
    /// 1-based.
    pub line: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// Its function, in [`Profile::frames`].
    pub frame: usize,
    pub total: f64,
    pub own: f64,
    pub children: Vec<usize>,
    pub parent: Option<usize>,
}

/// What the weights count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unit {
    #[default]
    Millis,
    Samples,
}

/// A call tree; its node 0 is the root, which stands for the whole run.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub frames: Vec<Frame>,
    pub nodes: Vec<Node>,
    pub unit: Unit,
    known: HashMap<Frame, usize>,
}

impl Default for Profile {
    fn default() -> Self {
        let root = Frame {
            name: "(all)".into(),
            ..Frame::default()
        };
        Self {
            frames: vec![root],
            nodes: vec![Node::default()],
            unit: Unit::Millis,
            known: HashMap::new(),
        }
    }
}

impl Profile {
    /// The index of a function, added the first time.
    pub fn frame(&mut self, frame: Frame) -> usize {
        if let Some(index) = self.known.get(&frame) {
            return *index;
        }
        self.frames.push(frame.clone());
        self.known.insert(frame, self.frames.len() - 1);
        self.frames.len() - 1
    }

    /// Adds `weight` to a stack of functions, from the outermost call to the innermost.
    pub fn add(&mut self, stack: &[usize], weight: f64) {
        if weight <= 0.0 {
            return;
        }
        let mut node = 0;
        self.nodes[0].total += weight;
        for frame in stack {
            let child = self.nodes[node]
                .children
                .iter()
                .copied()
                .find(|c| self.nodes[*c].frame == *frame);
            node = match child {
                Some(child) => child,
                None => {
                    self.nodes.push(Node {
                        frame: *frame,
                        parent: Some(node),
                        ..Node::default()
                    });
                    let index = self.nodes.len() - 1;
                    self.nodes[node].children.push(index);
                    index
                }
            };
            self.nodes[node].total += weight;
        }
        self.nodes[node].own += weight;
    }

    pub fn total(&self) -> f64 {
        self.nodes[0].total
    }

    /// The children of each node, the heaviest first.
    pub fn sort(&mut self) {
        for i in 0..self.nodes.len() {
            let mut children = std::mem::take(&mut self.nodes[i].children);
            children.sort_by(|a, b| self.nodes[*b].total.total_cmp(&self.nodes[*a].total));
            self.nodes[i].children = children;
        }
    }

    /// The functions with the time spent in them (self) and under them (total, a recursive call
    /// counted once), the most time spent in them first.
    pub fn hot(&self) -> Vec<Hot> {
        let mut by_frame: HashMap<usize, Hot> = HashMap::new();
        // Depth-first, with how many times each function is on the path.
        let mut on_path: HashMap<usize, usize> = HashMap::new();
        let mut stack: Vec<(usize, bool)> =
            self.nodes[0].children.iter().map(|c| (*c, false)).collect();
        while let Some((node, leaving)) = stack.pop() {
            let frame = self.nodes[node].frame;
            if leaving {
                if let Some(n) = on_path.get_mut(&frame) {
                    *n -= 1;
                }
                continue;
            }
            let entry = by_frame.entry(frame).or_insert(Hot {
                frame,
                own: 0.0,
                total: 0.0,
            });
            entry.own += self.nodes[node].own;
            let depth = on_path.entry(frame).or_insert(0);
            if *depth == 0 {
                entry.total += self.nodes[node].total;
            }
            *depth += 1;
            stack.push((node, true));
            stack.extend(self.nodes[node].children.iter().map(|c| (*c, false)));
        }
        let mut all: Vec<Hot> = by_frame.into_values().collect();
        all.sort_by(|a, b| b.own.total_cmp(&a.own).then(b.total.total_cmp(&a.total)));
        all
    }

    /// The nodes from the root to `node`, both included.
    pub fn path(&self, node: usize) -> Vec<usize> {
        let mut path = vec![node];
        let mut at = node;
        while let Some(parent) = self.nodes[at].parent {
            path.push(parent);
            at = parent;
        }
        path.reverse();
        path
    }
}

/// A function and its times, in [`Profile::hot`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hot {
    pub frame: usize,
    pub own: f64,
    pub total: f64,
}

/// Reads a profile: a `.cpuprofile` of V8, or a speedscope file.
pub fn read(text: &str) -> Result<Profile, String> {
    read_with(text, None)
}

/// Reads a profile: a `.cpuprofile` of V8, a speedscope file, a processed profile of the
/// Firefox Profiler (samply), its native functions named with `symbols`, a profile of Go
/// (`go tool pprof -raw`) or the samples of Java Flight Recorder (`jfr print --json`).
pub fn read_with(text: &str, symbols: Option<&super::gecko::Symbols>) -> Result<Profile, String> {
    if super::pprof::is_raw(text) {
        let mut profile = super::pprof::read(text)?;
        profile.sort();
        return Ok(profile);
    }
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut profile = if value.get("nodes").is_some_and(Value::is_array) {
        cpuprofile(&value)?
    } else if value.get("profiles").is_some_and(Value::is_array) {
        speedscope(&value)?
    } else if super::gecko::is_gecko(&value) {
        super::gecko::read(&value, symbols)?
    } else if super::jfr::is_jfr(&value) {
        super::jfr::read(&value)?
    } else {
        return Err(tr!("profiler.unknown_format").into());
    };
    profile.sort();
    Ok(profile)
}

/// The `.cpuprofile` of V8 (Node.js `--cpu-prof`, Chrome): its nodes, the node each sample hit
/// and the time between samples, in microseconds.
pub fn cpuprofile(value: &Value) -> Result<Profile, String> {
    let nodes = value["nodes"].as_array().ok_or("nodes")?;
    let mut profile = Profile::default();
    // The parent of each node and its function, by id.
    let mut parent: HashMap<u64, u64> = HashMap::new();
    let mut frame_of: HashMap<u64, Option<usize>> = HashMap::new();
    let mut hits: HashMap<u64, f64> = HashMap::new();
    for node in nodes {
        let Some(id) = node["id"].as_u64() else {
            continue;
        };
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(child) = child.as_u64() {
                parent.insert(child, id);
            }
        }
        let call = &node["callFrame"];
        let name = call["functionName"].as_str().unwrap_or_default();
        // The root of V8 is the root of the tree.
        let frame = (name != "(root)").then(|| {
            let url = call["url"].as_str().unwrap_or_default();
            profile.frame(Frame {
                name: if name.is_empty() {
                    "(anonymous)".into()
                } else {
                    name.into()
                },
                file: (!url.is_empty()).then(|| url.to_string()),
                line: call["lineNumber"]
                    .as_i64()
                    .filter(|l| *l >= 0)
                    .map(|l| l as u32 + 1),
            })
        });
        frame_of.insert(id, frame);
        if let Some(count) = node["hitCount"].as_f64() {
            hits.insert(id, count);
        }
    }
    let samples = value["samples"].as_array();
    let deltas = value["timeDeltas"].as_array();
    // The time of each node: the time between its samples and the next ones.
    let mut time: HashMap<u64, f64> = HashMap::new();
    match (samples, deltas) {
        (Some(samples), Some(deltas)) if !samples.is_empty() => {
            for (i, sample) in samples.iter().enumerate() {
                let Some(id) = sample.as_u64() else {
                    continue;
                };
                let delta = deltas
                    .get(i + 1)
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    .max(0.0);
                *time.entry(id).or_insert(0.0) += delta / 1000.0;
            }
        }
        _ => {
            profile.unit = Unit::Samples;
            time = hits;
        }
    }
    let mut stacks: HashMap<u64, Vec<usize>> = HashMap::new();
    for (id, weight) in time {
        let stack = stacks.entry(id).or_insert_with(|| {
            let mut stack = Vec::new();
            let mut at = Some(id);
            while let Some(node) = at {
                if let Some(Some(frame)) = frame_of.get(&node) {
                    stack.push(*frame);
                }
                at = parent.get(&node).copied();
            }
            stack.reverse();
            stack
        });
        let stack = stack.clone();
        profile.add(&stack, weight);
    }
    Ok(profile)
}

/// The speedscope format: shared frames, and profiles of samples (stacks of frames with their
/// weights) or of events (frames opened and closed at a time).
pub fn speedscope(value: &Value) -> Result<Profile, String> {
    let mut profile = Profile::default();
    let frames: Vec<usize> = value["shared"]["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            profile.frame(Frame {
                name: f["name"].as_str().unwrap_or("?").to_string(),
                file: f["file"].as_str().map(str::to_string),
                line: f["line"].as_u64().map(|l| l as u32),
            })
        })
        .collect();
    let profiles = value["profiles"].as_array().ok_or("profiles")?;
    let several = profiles.len() > 1;
    let mut samples_only = true;
    for p in profiles {
        let scale = match p["unit"].as_str().unwrap_or("none") {
            "nanoseconds" => Some(1e-6),
            "microseconds" => Some(1e-3),
            "milliseconds" => Some(1.0),
            "seconds" => Some(1e3),
            _ => None,
        };
        samples_only &= scale.is_none();
        let scale = scale.unwrap_or(1.0);
        // The threads of a program each under their name.
        let thread = several.then(|| {
            profile.frame(Frame {
                name: p["name"].as_str().unwrap_or("thread").to_string(),
                ..Frame::default()
            })
        });
        let base: Vec<usize> = thread.into_iter().collect();
        let map = |i: &Value| i.as_u64().and_then(|i| frames.get(i as usize)).copied();
        match p["type"].as_str() {
            Some("sampled") => {
                let weights = p["weights"].as_array();
                for (i, sample) in p["samples"].as_array().into_iter().flatten().enumerate() {
                    let mut stack = base.clone();
                    stack.extend(sample.as_array().into_iter().flatten().filter_map(map));
                    let weight = weights
                        .and_then(|w| w.get(i))
                        .and_then(Value::as_f64)
                        .unwrap_or(1.0);
                    profile.add(&stack, weight * scale);
                }
            }
            Some("evented") => {
                let mut stack = base.clone();
                let mut last: Option<f64> = None;
                for event in p["events"].as_array().into_iter().flatten() {
                    let Some(at) = event["at"].as_f64() else {
                        continue;
                    };
                    if let Some(last) = last
                        && stack.len() > base.len()
                    {
                        profile.add(&stack, (at - last) * scale);
                    }
                    last = Some(at);
                    match event["type"].as_str() {
                        Some("O") => {
                            if let Some(frame) = map(&event["frame"]) {
                                stack.push(frame);
                            }
                        }
                        Some("C") if stack.len() > base.len() => {
                            stack.pop();
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if samples_only {
        profile.unit = Unit::Samples;
    }
    Ok(profile)
}

/// `12.3 ms`, `1.2 s`, `340 samples`.
pub fn shown(value: f64, unit: Unit) -> String {
    match unit {
        Unit::Samples => trf!("profiler.samples", count = value.round() as u64),
        Unit::Millis if value >= 1000.0 => format!("{:.2} s", value / 1000.0),
        Unit::Millis if value >= 10.0 => format!("{value:.0} ms"),
        Unit::Millis => format!("{value:.1} ms"),
    }
}

#[cfg(test)]
#[path = "../../../test/features/profiler/profile_tests.rs"]
mod tests;
