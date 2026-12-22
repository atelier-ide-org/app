//! What the IDE reads of a Kotlin file by itself: its declarations (classes, functions,
//! properties) with their annotations, for the structure, the navigation in the file, the
//! completion of its names and the icons of `main` and of the tests.

use crate::languages::{
    Completion, Diagnostic, ItemKind, Location, Symbol,
    lexical::{self, Decl, Kind, Spec, Token},
};
use std::ops::Range;

pub const KEYWORDS: &[&str] = &[
    "abstract",
    "annotation",
    "as",
    "break",
    "by",
    "catch",
    "class",
    "companion",
    "const",
    "constructor",
    "continue",
    "crossinline",
    "data",
    "do",
    "else",
    "enum",
    "false",
    "final",
    "finally",
    "for",
    "fun",
    "if",
    "import",
    "in",
    "infix",
    "init",
    "inline",
    "inner",
    "interface",
    "internal",
    "is",
    "lateinit",
    "noinline",
    "null",
    "object",
    "open",
    "operator",
    "out",
    "override",
    "package",
    "private",
    "protected",
    "public",
    "reified",
    "return",
    "sealed",
    "super",
    "suspend",
    "tailrec",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "val",
    "value",
    "var",
    "vararg",
    "when",
    "where",
    "while",
];

/// The words that qualify a declaration.
const MODIFIERS: &[&str] = &[
    "abstract",
    "actual",
    "annotation",
    "companion",
    "const",
    "data",
    "enum",
    "expect",
    "external",
    "final",
    "infix",
    "inline",
    "inner",
    "internal",
    "lateinit",
    "open",
    "operator",
    "override",
    "private",
    "protected",
    "public",
    "sealed",
    "suspend",
    "tailrec",
    "value",
];

pub const SPEC: Spec = Spec {
    keywords: KEYWORDS,
    nested_comments: true,
    csharp: false,
    source: "kotlin",
};

/// What a `{` opens.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Block {
    /// The body of a class, an interface or an object: its members are declarations.
    Type(String),
    /// Code: what is declared in it is local.
    Code,
}

/// The package a file declares; empty without one.
pub fn package(text: &str) -> String {
    text.lines()
        .find_map(|l| l.trim().strip_prefix("package "))
        .map(|p| p.trim().trim_end_matches(';').trim().to_string())
        .unwrap_or_default()
}

fn punct(tokens: &[Token], i: usize, c: char) -> bool {
    tokens.get(i).is_some_and(|t| t.kind == Kind::Punct(c))
}

/// The declarations of a file, in the order of the text.
pub fn declarations(text: &str) -> Vec<Decl> {
    let lexed = lexical::lex(text, &SPEC);
    let tokens = &lexed.tokens;
    let namespace = package(text);
    let mut out: Vec<Decl> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    // What the next `{` opens, and the parentheses of a class header (its properties).
    let mut pending: Option<Block> = None;
    let mut parens = 0usize;
    let mut annotations: Vec<String> = Vec::new();
    let mut modifiers: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let token = &tokens[i];
        let local = blocks.iter().any(|b| *b == Block::Code);
        match token.kind {
            Kind::Punct('{') => {
                blocks.push(pending.take().unwrap_or(Block::Code));
                annotations.clear();
                modifiers.clear();
                parens = 0;
            }
            Kind::Punct('}') => {
                blocks.pop();
                pending = None;
                annotations.clear();
                modifiers.clear();
            }
            Kind::Punct('(') => parens += 1,
            Kind::Punct(')') => parens = parens.saturating_sub(1),
            Kind::Punct('@') if !local => {
                // `@Test`, `@org.junit.Test`, `@field:JvmStatic`, then its arguments.
                let mut j = i + 1;
                let mut name = String::new();
                while let Some(t) = tokens.get(j) {
                    if t.kind == Kind::Word {
                        name = lexical::word(text, t).to_string();
                        j += 1;
                        if punct(tokens, j, '.') || punct(tokens, j, ':') {
                            j += 1;
                            continue;
                        }
                    }
                    break;
                }
                if !name.is_empty() {
                    annotations.push(name);
                }
                i = lexical::skip_group(tokens, j, '(', ')');
                continue;
            }
            Kind::Word if !local => {
                let word = lexical::word(text, token);
                let after_member =
                    i > 0 && (punct(tokens, i - 1, '.') || punct(tokens, i - 1, ':'));
                match word {
                    _ if MODIFIERS.contains(&word) && !after_member => {
                        modifiers.push(word.to_string());
                    }
                    "class" | "interface" | "object" | "typealias" if !after_member => {
                        let named = tokens.get(i + 1).filter(|t| t.kind == Kind::Word);
                        let name = match named {
                            Some(t) => lexical::word(text, t).to_string(),
                            // `companion object {`: its members belong to the class.
                            None if word == "object"
                                && modifiers.iter().any(|m| m == "companion") =>
                            {
                                "Companion".to_string()
                            }
                            // `object : Listener {}`: an expression.
                            None => {
                                pending = Some(Block::Code);
                                i += 1;
                                continue;
                            }
                        };
                        let range = named.map_or(token.range.clone(), |t| t.range.clone());
                        let kind = match word {
                            "interface" => ItemKind::Interface,
                            "class" if modifiers.iter().any(|m| m == "enum") => ItemKind::Enum,
                            _ => ItemKind::Class,
                        };
                        let parents = parents(&blocks);
                        out.push(Decl {
                            name: name.clone(),
                            kind,
                            range,
                            detail: String::new(),
                            namespace: namespace.clone(),
                            depth: parents.len(),
                            parents,
                            annotations: std::mem::take(&mut annotations),
                            modifiers: std::mem::take(&mut modifiers),
                        });
                        pending = (word != "typealias").then_some(Block::Type(name));
                        parens = 0;
                        i += if named.is_some() { 2 } else { 1 };
                        continue;
                    }
                    "fun" if !after_member => {
                        let mut j = lexical::skip_group(tokens, i + 1, '<', '>');
                        let mut name: Option<&Token> = None;
                        // `fun <T> List<T>.second(`: the last name before the parameters.
                        while let Some(t) = tokens.get(j) {
                            match t.kind {
                                Kind::Word => name = Some(t),
                                Kind::Punct('<') => {
                                    j = lexical::skip_group(tokens, j, '<', '>');
                                    continue;
                                }
                                Kind::Punct('.' | '?') => {}
                                _ => break,
                            }
                            j += 1;
                        }
                        if let Some(name) = name.filter(|_| punct(tokens, j, '(')) {
                            let parents = parents(&blocks);
                            out.push(Decl {
                                name: lexical::word(text, name).to_string(),
                                kind: if parents.is_empty() {
                                    ItemKind::Function
                                } else {
                                    ItemKind::Method
                                },
                                range: name.range.clone(),
                                detail: lexical::parameters(text, tokens, j),
                                namespace: namespace.clone(),
                                depth: parents.len(),
                                parents,
                                annotations: std::mem::take(&mut annotations),
                                modifiers: std::mem::take(&mut modifiers),
                            });
                        }
                        pending = Some(Block::Code);
                        i = lexical::skip_group(tokens, j, '(', ')');
                        continue;
                    }
                    "init" | "get" | "set" | "constructor" if !after_member => {
                        pending = Some(Block::Code);
                    }
                    "val" | "var" if !after_member => {
                        // In parentheses, only those of a class header are properties.
                        let header = matches!(pending, Some(Block::Type(_)));
                        if parens == 0 || header {
                            let mut j = lexical::skip_group(tokens, i + 1, '<', '>');
                            // `val String.size`: the name after the receiver.
                            while punct(tokens, j + 1, '.') {
                                j += 2;
                            }
                            if let Some(name) = tokens.get(j).filter(|t| t.kind == Kind::Word) {
                                let mut parents = parents(&blocks);
                                if header
                                    && parens > 0
                                    && let Some(Block::Type(owner)) = &pending
                                {
                                    parents.push(owner.clone());
                                }
                                let constant = modifiers.iter().any(|m| m == "const");
                                out.push(Decl {
                                    name: lexical::word(text, name).to_string(),
                                    kind: if constant {
                                        ItemKind::Constant
                                    } else if parents.is_empty() {
                                        ItemKind::Variable
                                    } else {
                                        ItemKind::Property
                                    },
                                    range: name.range.clone(),
                                    detail: String::new(),
                                    namespace: namespace.clone(),
                                    depth: parents.len(),
                                    parents,
                                    annotations: std::mem::take(&mut annotations),
                                    modifiers: std::mem::take(&mut modifiers),
                                });
                                i = j + 1;
                                continue;
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The names of the types a declaration is in.
fn parents(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Type(name) => Some(name.clone()),
            Block::Code => None,
        })
        .collect()
}

pub fn syntax_errors(text: &str) -> Vec<Diagnostic> {
    lexical::syntax_errors(text, &SPEC)
}

pub fn symbols(text: &str) -> Vec<Symbol> {
    lexical::symbols(&declarations(text))
}

pub fn highlights(text: &str, offset: usize) -> Vec<Range<usize>> {
    lexical::highlights(text, offset, &SPEC)
}

pub fn definition(text: &str, offset: usize) -> Vec<Location> {
    lexical::definition(text, offset, &SPEC, &declarations(text))
}

pub fn complete(text: &str, offset: usize, explicit: bool) -> Option<Completion> {
    lexical::complete(text, offset, explicit, &SPEC, &declarations(text))
}

/// The test annotations of JUnit, kotlin.test and TestNG, and whether one makes several tests.
pub fn test_annotation(name: &str) -> Option<bool> {
    match name {
        "Test" => Some(false),
        "ParameterizedTest" | "RepeatedTest" | "TestFactory" | "TestTemplate" => Some(true),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../../test/languages/kotlin/analysis/tests.rs"]
mod tests;
