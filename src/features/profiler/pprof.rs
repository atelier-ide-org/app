//! The profiles of Go, as `go tool pprof -raw` writes them: the kinds of values of the samples,
//! each sample (its values, then its locations from the innermost), then each location (an
//! address with its function, file and line; the functions inlined there on the next lines, the
//! innermost first).
//!
//! ```text
//! PeriodType: cpu nanoseconds
//! Period: 10000000
//! Samples:
//! samples/count cpu/nanoseconds
//!           2   20000000: 1 2
//! Locations
//!      1: 0x4a2b3c M=1 main.fib /src/main.go:10 s=8
//!      2: 0x4a2c10 M=1 main.main /src/main.go:20 s=18
//! Mappings
//! ```

use super::profile::{Frame, Profile, Unit};
use std::collections::HashMap;

/// Whether a text is a profile written by `go tool pprof -raw`.
pub fn is_raw(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}');
    text.lines()
        .take(16)
        .any(|l| l.starts_with("PeriodType:") || l.trim() == "Samples:")
        && text.contains("\nLocations")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Head,
    Kinds,
    Samples,
    Locations,
    Mappings,
}

/// Reads the profile. The time of CPU (`cpu/nanoseconds`) weighs the samples, in milliseconds;
/// without it, their last value does, as a number of samples.
pub fn read(text: &str) -> Result<Profile, String> {
    let mut part = Part::Head;
    let mut column = 0;
    let mut scale = 1.0;
    let mut unit = Unit::Samples;
    let mut samples: Vec<(f64, Vec<u64>)> = Vec::new();
    // The functions of each location, the innermost first.
    let mut locations: HashMap<u64, Vec<Frame>> = HashMap::new();
    let mut last: Option<u64> = None;
    for line in text.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        match trimmed {
            "Samples:" => {
                part = Part::Kinds;
                continue;
            }
            "Locations" => {
                part = Part::Locations;
                continue;
            }
            "Mappings" => {
                part = Part::Mappings;
                continue;
            }
            _ => {}
        }
        match part {
            Part::Kinds => {
                let kinds: Vec<&str> = trimmed.split_whitespace().collect();
                let time = kinds.iter().position(|k| {
                    k.split('/')
                        .nth(1)
                        .is_some_and(|u| u.starts_with("nanoseconds"))
                });
                match time {
                    Some(at) => {
                        column = at;
                        scale = 1e-6;
                        unit = Unit::Millis;
                    }
                    None => column = kinds.len().saturating_sub(1),
                }
                part = Part::Samples;
            }
            Part::Samples => {
                // A line of labels (`bytes:[64]`) has no numbers before its colon.
                let Some((values, ids)) = trimmed.split_once(':') else {
                    continue;
                };
                let values: Option<Vec<f64>> =
                    values.split_whitespace().map(|v| v.parse().ok()).collect();
                let ids: Option<Vec<u64>> =
                    ids.split_whitespace().map(|v| v.parse().ok()).collect();
                if let (Some(values), Some(ids)) = (values, ids)
                    && let Some(value) = values.get(column)
                {
                    samples.push((value * scale, ids));
                }
            }
            Part::Locations => {
                let (id, rest) = match location(trimmed) {
                    Some((id, rest)) => {
                        last = Some(id);
                        (id, rest)
                    }
                    None => match last {
                        Some(id) => (id, trimmed),
                        None => continue,
                    },
                };
                let frames = locations.entry(id).or_default();
                if let Some(frame) = function(rest) {
                    frames.push(frame);
                }
            }
            Part::Head | Part::Mappings => {}
        }
    }
    if samples.is_empty() {
        return Err(tr!("profiler.unknown_format").into());
    }
    let mut profile = Profile::default();
    profile.unit = unit;
    let unknown = Frame {
        name: "?".into(),
        ..Frame::default()
    };
    let mut indexes: HashMap<u64, Vec<usize>> = HashMap::new();
    for (weight, ids) in samples {
        let mut stack = Vec::new();
        // From the outermost call: the last location, its outermost function first.
        for id in ids.iter().rev() {
            if !indexes.contains_key(id) {
                let frames = match locations.get(id) {
                    Some(frames) if !frames.is_empty() => frames.clone(),
                    _ => vec![unknown.clone()],
                };
                let found = frames.into_iter().rev().map(|f| profile.frame(f)).collect();
                indexes.insert(*id, found);
            }
            stack.extend(&indexes[id]);
        }
        profile.add(&stack, weight);
    }
    Ok(profile)
}

/// The first line of a location, `1: 0x4a2b3c M=1 [F] main.fib /src/main.go:10 s=8`: its number,
/// and what follows its address and mapping.
fn location(line: &str) -> Option<(u64, &str)> {
    let (id, rest) = line.split_once(": ")?;
    let id = id.trim().parse().ok()?;
    let rest = rest.trim_start().strip_prefix("0x")?;
    let mut rest = rest.trim_start_matches(|c: char| c.is_ascii_hexdigit());
    for mark in ["M=", "[F]"] {
        let trimmed = rest.trim_start();
        if let Some(after) = trimmed.strip_prefix(mark) {
            rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
        }
    }
    Some((id, rest.trim()))
}

/// A function of a location: `main.fib /src/main.go:10 s=8`, or `main.fib C:/src/main.go:10:5
/// s=8` with a column (recent versions), `??` when unknown.
pub fn function(text: &str) -> Option<Frame> {
    let text = text.trim();
    if text.is_empty() || text == "??" {
        return None;
    }
    let body = match text.rfind(" s=") {
        Some(at) => &text[..at],
        None => text,
    };
    let (name, place) = body.split_once(' ').unwrap_or((body, ""));
    let (file, line) = place_of(place.trim());
    Some(Frame {
        name: name.to_string(),
        file: (!file.is_empty()).then(|| file.to_string()),
        line,
    })
}

/// `file:line` or `file:line:column`: the file and its line. The file may have a colon of its
/// own (`C:/src/a.go`).
fn place_of(place: &str) -> (&str, Option<u32>) {
    let Some((file, number)) = place.rsplit_once(':') else {
        return (place, None);
    };
    let Ok(number) = number.parse::<u32>() else {
        return (place, None);
    };
    match file.rsplit_once(':') {
        Some((before, line)) if !before.is_empty() && line.parse::<u32>().is_ok() => {
            (before, line.parse().ok())
        }
        _ => (file, Some(number)),
    }
}

#[cfg(test)]
#[path = "../../../test/features/profiler/pprof_tests.rs"]
mod tests;
