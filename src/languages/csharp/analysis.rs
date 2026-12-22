//! What the IDE reads of a C# file by itself: its namespaces, types and members with their
//! attributes, for the structure, the navigation in the file, the completion of its names and
//! the icons of `Main` and of the tests.

use crate::languages::{
    Completion, Diagnostic, ItemKind, Location, Symbol,
    lexical::{self, Decl, Kind, Spec, Token},
};
use std::ops::Range;

pub const KEYWORDS: &[&str] = &[
    "abstract",
    "as",
    "async",
    "await",
    "base",
    "bool",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "checked",
    "class",
    "const",
    "continue",
    "decimal",
    "default",
    "delegate",
    "do",
    "double",
    "else",
    "enum",
    "event",
    "explicit",
    "extern",
    "false",
    "finally",
    "fixed",
    "float",
    "for",
    "foreach",
    "get",
    "goto",
    "if",
    "implicit",
    "in",
    "init",
    "int",
    "interface",
    "internal",
    "is",
    "lock",
    "long",
    "namespace",
    "new",
    "null",
    "object",
    "operator",
    "out",
    "override",
    "params",
    "partial",
    "private",
    "protected",
    "public",
    "readonly",
    "record",
    "ref",
    "required",
    "return",
    "sbyte",
    "sealed",
    "set",
    "short",
    "sizeof",
    "static",
    "string",
    "struct",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "uint",
    "ulong",
    "unchecked",
    "unsafe",
    "ushort",
    "using",
    "var",
    "virtual",
    "void",
    "volatile",
    "where",
    "while",
    "yield",
];

const MODIFIERS: &[&str] = &[
    "abstract",
    "async",
    "const",
    "extern",
    "file",
    "internal",
    "new",
    "override",
    "partial",
    "private",
    "protected",
    "public",
    "readonly",
    "required",
    "sealed",
    "static",
    "unsafe",
    "virtual",
    "volatile",
];

pub const SPEC: Spec = Spec {
    keywords: KEYWORDS,
    nested_comments: false,
    csharp: true,
    source: "csharp",
};

/// What a `{` opens.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Block {
    Namespace(String),
    /// The body of a class, a struct, an interface or a record: its members are declarations.
    Type(String),
    /// The members of an enum.
    Enum,
    /// Code, or the accessors of a property: nothing declared there shows.
    Code,
}

fn punct(tokens: &[Token], i: usize, c: char) -> bool {
    tokens.get(i).is_some_and(|t| t.kind == Kind::Punct(c))
}

/// The dotted name that starts at `at` (`Acme.Tools`), and the index after it.
fn dotted(text: &str, tokens: &[Token], at: usize) -> (String, usize) {
    let mut name = String::new();
    let mut j = at;
    while let Some(t) = tokens.get(j).filter(|t| t.kind == Kind::Word) {
        name.push_str(lexical::word(text, t));
        j += 1;
        if punct(tokens, j, '.') {
            name.push('.');
            j += 1;
        } else {
            break;
        }
    }
    (name, j)
}

struct Reader<'a> {
    text: &'a str,
    tokens: &'a [Token],
    out: Vec<Decl>,
    blocks: Vec<Block>,
    /// The namespace of `namespace Acme;`, for the rest of the file.
    file_namespace: Option<String>,
    attributes: Vec<String>,
}

impl Reader<'_> {
    fn namespace(&self) -> String {
        let mut parts: Vec<&str> = self.file_namespace.iter().map(String::as_str).collect();
        for block in &self.blocks {
            if let Block::Namespace(name) = block {
                parts.push(name);
            }
        }
        parts.join(".")
    }

    fn parents(&self) -> Vec<String> {
        self.blocks
            .iter()
            .filter_map(|b| match b {
                Block::Type(name) => Some(name.clone()),
                _ => None,
            })
            .collect()
    }

    fn depth(&self) -> usize {
        usize::from(self.file_namespace.is_some())
            + self
                .blocks
                .iter()
                .filter(|b| matches!(b, Block::Namespace(_) | Block::Type(_) | Block::Enum))
                .count()
    }

    fn push(&mut self, name: &Token, kind: ItemKind, detail: String, modifiers: Vec<String>) {
        let decl = Decl {
            name: lexical::word(self.text, name).to_string(),
            kind,
            range: name.range.clone(),
            detail,
            namespace: self.namespace(),
            parents: self.parents(),
            depth: self.depth(),
            annotations: std::mem::take(&mut self.attributes),
            modifiers,
        };
        self.out.push(decl);
    }

    /// `[Fact]`, `[Theory, InlineData(1)]`: the names of the attributes, and the index after them.
    fn attributes(&mut self, at: usize) -> usize {
        let end = lexical::skip_group(self.tokens, at, '[', ']');
        let mut j = at + 1;
        let mut expect = true;
        while j < end {
            let t = &self.tokens[j];
            match t.kind {
                Kind::Word if expect => {
                    let (name, next) = dotted(self.text, self.tokens, j);
                    let short = name.rsplit('.').next().unwrap_or(&name);
                    let short = short.strip_suffix("Attribute").unwrap_or(short);
                    // `[assembly: …]`, `[return: …]` say where it goes.
                    if !punct(self.tokens, next, ':') {
                        self.attributes.push(short.to_string());
                    }
                    expect = false;
                    j = lexical::skip_group(self.tokens, next, '(', ')');
                    continue;
                }
                Kind::Punct(',') => expect = true,
                _ => {}
            }
            j += 1;
        }
        end
    }

    /// A member of a type: the words from `start` up to `end`, which is `(`, `{`, `=>`, `=` or `;`.
    fn member(&mut self, start: usize, end: usize) -> Option<ItemKind> {
        let header = &self.tokens[start..end];
        let mut modifiers = Vec::new();
        for t in header.iter().filter(|t| t.kind == Kind::Word) {
            let word = lexical::word(self.text, t);
            if MODIFIERS.contains(&word) || word == "const" || word == "event" {
                modifiers.push(word.to_string());
            }
        }
        // `T Get<T>(`: the name is before its type parameters.
        let mut last = end;
        if last > start && self.tokens[last - 1].kind == Kind::Punct('>') {
            let mut depth = 0;
            while last > start {
                last -= 1;
                match self.tokens[last].kind {
                    Kind::Punct('>') => depth += 1,
                    Kind::Punct('<') => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        let name = (start..last)
            .rev()
            .map(|i| &self.tokens[i])
            .next()
            .filter(|t| t.kind == Kind::Word)?
            .clone();
        let word = lexical::word(self.text, &name);
        if KEYWORDS.contains(&word) && word != "get" && word != "set" {
            return None;
        }
        // `operator +`, `this[int i]` and the like are left out.
        let kind = match self.tokens[end].kind {
            Kind::Punct('(') => ItemKind::Method,
            _ if modifiers.iter().any(|m| m == "const") => ItemKind::Constant,
            Kind::Punct('{') => ItemKind::Property,
            Kind::Punct('=') if punct(self.tokens, end + 1, '>') => ItemKind::Property,
            _ => ItemKind::Variable,
        };
        // A field needs a type before its name.
        if kind != ItemKind::Method && end - start < 2 {
            return None;
        }
        let detail = if kind == ItemKind::Method {
            lexical::parameters(self.text, self.tokens, end)
        } else {
            String::new()
        };
        self.push(&name, kind, detail, modifiers);
        Some(kind)
    }
}

/// The declarations of a file, in the order of the text.
pub fn declarations(text: &str) -> Vec<Decl> {
    let lexed = lexical::lex(text, &SPEC);
    let tokens = &lexed.tokens;
    let mut reader = Reader {
        text,
        tokens,
        out: Vec::new(),
        blocks: Vec::new(),
        file_namespace: None,
        attributes: Vec::new(),
    };
    // What the next `{` opens; where the words of the current member start; whether the rest
    // of the member until `;` is code (an initializer, an expression body).
    let mut pending: Option<Block> = None;
    let mut start: Option<usize> = None;
    let mut skipping = false;
    let mut i = 0;
    while i < tokens.len() {
        let token = &tokens[i];
        let local = reader.blocks.iter().any(|b| *b == Block::Code);
        let in_type = matches!(reader.blocks.last(), Some(Block::Type(_)));
        match token.kind {
            Kind::Punct('{') => {
                let block = pending.take().unwrap_or(Block::Code);
                if !local
                    && in_type
                    && !skipping
                    && let Some(from) = start
                {
                    reader.member(from, i);
                }
                reader.blocks.push(block);
                start = None;
                skipping = false;
                reader.attributes.clear();
            }
            Kind::Punct('}') => {
                reader.blocks.pop();
                pending = None;
                start = None;
                skipping = false;
                reader.attributes.clear();
            }
            Kind::Punct(';') if !local => {
                if in_type
                    && !skipping
                    && let Some(from) = start
                {
                    reader.member(from, i);
                }
                pending = None;
                start = None;
                skipping = false;
                reader.attributes.clear();
            }
            _ if local || skipping => {}
            Kind::Punct('[') if start.is_none() => {
                i = reader.attributes(i);
                continue;
            }
            Kind::Word if matches!(reader.blocks.last(), Some(Block::Enum)) => {
                let after = i == 0
                    || punct(tokens, i - 1, '{')
                    || punct(tokens, i - 1, ',')
                    || punct(tokens, i - 1, ']');
                if after {
                    reader.push(token, ItemKind::Constant, String::new(), Vec::new());
                }
            }
            Kind::Word => {
                let word = lexical::word(text, token);
                match word {
                    "namespace" => {
                        let (name, next) = dotted(text, tokens, i + 1);
                        if let Some(first) = tokens.get(i + 1).filter(|_| !name.is_empty()) {
                            let range = first.range.start..tokens[next - 1].range.end;
                            let decl = Decl {
                                name: name.clone(),
                                kind: ItemKind::Module,
                                range,
                                detail: String::new(),
                                namespace: reader.namespace(),
                                parents: Vec::new(),
                                depth: reader.depth(),
                                annotations: Vec::new(),
                                modifiers: Vec::new(),
                            };
                            reader.out.push(decl);
                            if punct(tokens, next, ';') {
                                reader.file_namespace = Some(name);
                            } else {
                                pending = Some(Block::Namespace(name));
                            }
                        }
                        i = next;
                        continue;
                    }
                    "class" | "struct" | "interface" | "enum" | "record"
                        if tokens.get(i + 1).is_some_and(|t| t.kind == Kind::Word) =>
                    {
                        // `record struct Point`: the name is after both.
                        let mut j = i + 1;
                        if word == "record"
                            && matches!(lexical::word(text, &tokens[j]), "struct" | "class")
                        {
                            j += 1;
                        }
                        let Some(name) = tokens.get(j).filter(|t| t.kind == Kind::Word) else {
                            i += 1;
                            continue;
                        };
                        let mut modifiers = Vec::new();
                        if let Some(from) = start {
                            for t in &tokens[from..i] {
                                let m = lexical::word(text, t);
                                if MODIFIERS.contains(&m) {
                                    modifiers.push(m.to_string());
                                }
                            }
                        }
                        let kind = match word {
                            "interface" => ItemKind::Interface,
                            "enum" => ItemKind::Enum,
                            _ => ItemKind::Class,
                        };
                        let named = lexical::word(text, name).to_string();
                        // `record Person(string Name)`: its parameters.
                        let after = lexical::skip_group(tokens, j + 1, '<', '>');
                        let detail = if punct(tokens, after, '(') {
                            lexical::parameters(text, tokens, after)
                        } else {
                            String::new()
                        };
                        reader.push(name, kind, detail, modifiers);
                        pending = Some(if word == "enum" {
                            Block::Enum
                        } else {
                            Block::Type(named)
                        });
                        // The header (base types, constraints) is no member.
                        skipping = true;
                        start = None;
                        i = after;
                        continue;
                    }
                    _ => {
                        if start.is_none() {
                            start = Some(i);
                        }
                    }
                }
            }
            Kind::Punct('(') if in_type => {
                if let Some(from) = start {
                    let kind = reader.member(from, i);
                    if kind.is_some() {
                        pending = Some(Block::Code);
                    }
                }
                // The parameters, then a body or `=> …;`.
                skipping = true;
                start = None;
                i = lexical::skip_group(tokens, i, '(', ')');
                continue;
            }
            Kind::Punct('=') if in_type => {
                if let Some(from) = start {
                    reader.member(from, i);
                }
                skipping = true;
                start = None;
            }
            _ => {
                if start.is_none() && token.kind != Kind::Punct(',') {
                    start = Some(i);
                }
            }
        }
        i += 1;
    }
    reader.out
}

/// The line of the first statement of a program written without `Main`, when the file has one.
pub fn top_level_statement(text: &str) -> Option<usize> {
    let lexed = lexical::lex(text, &SPEC);
    let tokens = &lexed.tokens;
    let (mut depth, mut brackets) = (0usize, 0usize);
    let mut first: Option<usize> = None;
    // In a declaration (`using`, `namespace`, a type) until its `;` or its `{`.
    let mut declaring = false;
    for (i, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Punct('{') => {
                if depth == 0 {
                    first = None;
                    declaring = false;
                }
                depth += 1;
            }
            Kind::Punct('}') => depth = depth.saturating_sub(1),
            Kind::Punct('[') => brackets += 1,
            Kind::Punct(']') => brackets = brackets.saturating_sub(1),
            Kind::Punct(';') if depth == 0 => {
                if let Some(from) = first.take()
                    && !declaring
                {
                    return Some(
                        crate::languages::lsp::to_position(text, tokens[from].range.start).0,
                    );
                }
                declaring = false;
            }
            _ if depth == 0 && brackets == 0 && first.is_none() && !declaring => {
                let word = lexical::word(text, token);
                if token.kind == Kind::Word
                    && matches!(
                        word,
                        "class"
                            | "struct"
                            | "interface"
                            | "enum"
                            | "record"
                            | "namespace"
                            | "using"
                            | "global"
                            | "extern"
                            | "delegate"
                    )
                {
                    declaring = true;
                } else if token.kind != Kind::Word || !MODIFIERS.contains(&word) {
                    first = Some(i);
                }
            }
            _ => {}
        }
    }
    None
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

/// The test attributes of xUnit, NUnit and MSTest, and whether one makes several tests.
pub fn test_attribute(name: &str) -> Option<bool> {
    match name {
        "Fact" | "Test" | "TestMethod" => Some(false),
        "Theory" | "TestCase" | "TestCaseSource" | "DataTestMethod" | "DataRow" => Some(true),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../../test/languages/csharp/analysis/tests.rs"]
mod tests;
