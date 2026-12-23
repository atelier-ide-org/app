//! The profiles of the Firefox Profiler, in its processed format, as samply writes them
//! (`samply record --save-only -o profile.json.gz`): threads of samples, each sample a stack of
//! the stack table, each stack a frame and the stack it was called from, each frame a function of
//! the function table, the strings in a table of their own.
//!
//! samply does not name the functions of native code in the file: they are addresses in a library
//! until the profiler looks them up. With `--unstable-presymbolicate` it writes their names next to
//! the profile (`profile.json.syms.json`), which [`Symbols`] reads; without it, the functions
//! show as their library and address.

use super::profile::{Frame, Profile, Unit};
use serde_json::Value;
use std::collections::HashMap;

/// Whether a profile is in this format: threads, and the meta of the Firefox Profiler.
pub fn is_gecko(value: &Value) -> bool {
    value.get("threads").is_some_and(Value::is_array) && value.get("meta").is_some()
}

/// The names of the functions of the libraries, as samply's `--unstable-presymbolicate` writes
/// them: for each library (its debug name), its symbols sorted by address.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Symbols {
    libs: HashMap<String, Lib>,
}

#[derive(Default, Debug, Clone, PartialEq)]
struct Lib {
    /// Start address relative to the library, size, name.
    symbols: Vec<(u64, u64, String)>,
    /// Addresses looked up already by samply: address, name.
    known: HashMap<u64, String>,
}

impl Symbols {
    /// Reads the side file of samply: `{"string_table": [...], "data": [{"debug_name",
    /// "symbol_table": [{"rva", "size", "symbol"}], "known_addresses": [[address, index]]}]}`.
    /// A symbol may also be a string, or an entry an array `[rva, size, symbol]`.
    pub fn read(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let strings: Vec<&str> = value["string_table"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| s.as_str().unwrap_or_default())
            .collect();
        let string = |v: &Value| -> Option<String> {
            match v {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => strings.get(n.as_u64()? as usize).map(|s| s.to_string()),
                _ => None,
            }
        };
        let mut libs = HashMap::new();
        for lib in value["data"].as_array().into_iter().flatten() {
            let Some(name) = lib["debug_name"].as_str() else {
                continue;
            };
            let mut symbols: Vec<(u64, u64, String)> = Vec::new();
            for entry in lib["symbol_table"].as_array().into_iter().flatten() {
                let (rva, size, symbol) = match entry {
                    Value::Array(a) if a.len() >= 3 => (&a[0], &a[1], &a[2]),
                    _ => (&entry["rva"], &entry["size"], &entry["symbol"]),
                };
                if let (Some(rva), Some(symbol)) = (rva.as_u64(), string(symbol)) {
                    symbols.push((rva, size.as_u64().unwrap_or(0), symbol));
                }
            }
            symbols.sort_by_key(|s| s.0);
            let mut known = HashMap::new();
            for pair in lib["known_addresses"].as_array().into_iter().flatten() {
                let (Some(address), Some(index)) = (pair[0].as_u64(), pair[1].as_u64()) else {
                    continue;
                };
                if let Some((_, _, name)) = symbols.get(index as usize) {
                    known.insert(address, name.clone());
                }
            }
            libs.insert(name.to_string(), Lib { symbols, known });
        }
        Ok(Self { libs })
    }

    /// The name of the function at `address` of the library `lib`.
    pub fn lookup(&self, lib: &str, address: u64) -> Option<&str> {
        let lib = self.libs.get(lib)?;
        if let Some(name) = lib.known.get(&address) {
            return Some(name);
        }
        // The last symbol that starts at or before the address, if the address is inside it.
        let at = lib.symbols.partition_point(|s| s.0 <= address);
        let (start, size, name) = lib.symbols.get(at.checked_sub(1)?)?;
        (*size == 0 || address < start + size).then_some(name.as_str())
    }
}

/// The value at `i` of a column of a table (`{"length": n, "name": [...]}`).
fn cell<'a>(table: &'a Value, column: &str, i: usize) -> &'a Value {
    table[column].get(i).unwrap_or(&Value::Null)
}

fn index(value: &Value) -> Option<usize> {
    value.as_u64().map(|i| i as usize)
}

/// Reads a processed profile of the Firefox Profiler into a call tree, its native functions
/// named with `symbols` when they are given.
pub fn read(value: &Value, symbols: Option<&Symbols>) -> Result<Profile, String> {
    let threads = value["threads"].as_array().ok_or("threads")?;
    // The strings are shared by the threads in the recent versions of the format.
    let shared = value["shared"]["stringArray"].as_array();
    let libs = value["libs"].as_array();
    // Each sample lasts the interval, in milliseconds.
    let interval = value["meta"]["interval"].as_f64().filter(|i| *i > 0.0);
    let mut profile = Profile::default();
    if interval.is_none() {
        profile.unit = Unit::Samples;
    }
    let sampled: Vec<&Value> = threads
        .iter()
        .filter(|t| {
            t["samples"]["stack"]
                .as_array()
                .is_some_and(|s| !s.is_empty())
        })
        .collect();
    if sampled.is_empty() && threads.iter().any(|t| t["samples"].get("schema").is_some()) {
        return Err(tr!("profiler.unknown_format").into());
    }
    let several = sampled.len() > 1;
    for thread in sampled {
        let strings = thread["stringArray"]
            .as_array()
            .or_else(|| thread["stringTable"].as_array())
            .or(shared);
        let string = |v: &Value| -> Option<String> {
            let s = strings?.get(index(v)?)?.as_str()?;
            Some(s.to_string())
        };
        let samples = &thread["samples"];
        let stacks = &thread["stackTable"];
        let frames = &thread["frameTable"];
        let funcs = &thread["funcTable"];
        let resources = &thread["resourceTable"];
        // How much each stack weighs: its samples, by their weight.
        let unit_weight = match samples["weightType"].as_str() {
            Some("tracing-ms") => 1.0,
            _ => interval.unwrap_or(1.0),
        };
        let mut weight_of: HashMap<usize, f64> = HashMap::new();
        for (i, stack) in samples["stack"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let Some(stack) = index(stack) else { continue };
            let weight = samples["weight"]
                .get(i)
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            *weight_of.entry(stack).or_insert(0.0) += weight * unit_weight;
        }
        // The function of each frame of the table, as the call tree knows it.
        let mut frame_of: HashMap<usize, usize> = HashMap::new();
        let mut frame = |profile: &mut Profile, f: usize| -> usize {
            if let Some(known) = frame_of.get(&f) {
                return *known;
            }
            let func = index(cell(frames, "func", f));
            let name = func.and_then(|func| string(cell(funcs, "name", func)));
            let lib = func
                .and_then(|func| index(cell(funcs, "resource", func)))
                .and_then(|r| index(cell(resources, "lib", r)))
                .and_then(|l| libs?.get(l));
            let lib_name = lib.and_then(|l| {
                l["debugName"]
                    .as_str()
                    .or_else(|| l["name"].as_str())
                    .map(str::to_string)
            });
            let address = cell(frames, "address", f).as_i64().filter(|a| *a >= 0);
            let name = match (name, &lib_name, address) {
                // An address samply did not name: the side file of symbols, else the address.
                (name, Some(lib), Some(address))
                    if name.as_deref().is_none_or(|n| n.starts_with("0x")) =>
                {
                    match symbols.and_then(|s| s.lookup(lib, address as u64)) {
                        Some(symbol) => symbol.to_string(),
                        None => format!("{lib}!0x{address:x}"),
                    }
                }
                (Some(name), _, _) => name,
                (None, _, _) => "?".into(),
            };
            let file = func.and_then(|func| string(cell(funcs, "fileName", func)));
            let line = cell(frames, "line", f)
                .as_u64()
                .or_else(|| func.and_then(|func| cell(funcs, "lineNumber", func).as_u64()))
                .map(|l| l as u32);
            let index = profile.frame(Frame { name, file, line });
            frame_of.insert(f, index);
            index
        };
        let thread_frame = several.then(|| {
            let name = thread["name"].as_str().unwrap_or("thread");
            let name = match thread["tid"]
                .as_u64()
                .or_else(|| thread["tid"].as_str()?.parse().ok())
            {
                Some(tid) => format!("{name} ({tid})"),
                None => name.to_string(),
            };
            profile.frame(Frame {
                name,
                ..Frame::default()
            })
        });
        let mut weights: Vec<(usize, f64)> = weight_of.into_iter().collect();
        weights.sort_by_key(|(stack, _)| *stack);
        for (stack, weight) in weights {
            // From the innermost call to the outermost, then turned around.
            let mut chain = Vec::new();
            let mut at = Some(stack);
            let mut guard = 0;
            while let Some(s) = at {
                guard += 1;
                if guard > 100_000 {
                    break;
                }
                if let Some(f) = index(cell(stacks, "frame", s)) {
                    chain.push(frame(&mut profile, f));
                }
                at = index(cell(stacks, "prefix", s));
            }
            chain.extend(thread_frame);
            chain.reverse();
            profile.add(&chain, weight);
        }
    }
    Ok(profile)
}

#[cfg(test)]
#[path = "../../../test/features/profiler/gecko_tests.rs"]
mod tests;
