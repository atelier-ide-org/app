//! Override Methods (Ctrl+O) in TypeScript and JavaScript.
//!
//! tsserver has no code action that overrides methods, so the IDE does it: it reads the classes
//! of a file (`classes`), the members of a class body (`members`), keeps those of the base
//! classes that a subclass may override (`overridable_members`) and writes their stubs
//! (`stub`, `insertion`). `override` is written when the `tsconfig.json` of the project asks for
//! it (`tsconfig_settings`). A small scanner is enough: it knows strings, templates, regular
//! expressions and comments, and matches brackets.

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Word,
    Punct(u8),
    Str,
    Num,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
    /// A line break comes before it.
    newline: bool,
}

fn is_word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

fn skip_string(b: &[u8], mut i: usize) -> usize {
    let quote = b[i];
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'\n' => return i,
            c if c == quote => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

fn skip_template(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'`' => return i + 1,
            b'$' if b.get(i + 1) == Some(&b'{') => i = skip_code(b, i + 2),
            _ => i += 1,
        }
    }
    b.len()
}

/// The code of a `${…}` of a template, up to its closing brace.
fn skip_code(b: &[u8], mut i: usize) -> usize {
    let mut depth = 0;
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => i = skip_string(b, i),
            b'`' => i = skip_template(b, i),
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => i = skip_block_comment(b, i),
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' if depth == 0 => return i + 1,
            b'}' => {
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    b.len()
}

fn skip_block_comment(b: &[u8], i: usize) -> usize {
    let mut j = i + 2;
    while j + 1 < b.len() {
        if b[j] == b'*' && b[j + 1] == b'/' {
            return j + 2;
        }
        j += 1;
    }
    b.len()
}

fn skip_regex(b: &[u8], mut i: usize) -> usize {
    i += 1;
    let mut class = false;
    while i < b.len() {
        match b[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'\n' => return i,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                i += 1;
                while i < b.len() && is_word_byte(b[i]) {
                    i += 1;
                }
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    b.len()
}

fn regex_allowed(text: &str, previous: Option<&Token>) -> bool {
    match previous {
        None => true,
        Some(t) => match t.kind {
            Kind::Punct(c) => b"(,=:[!&|?{};+-*%<>~^".contains(&c),
            Kind::Word => matches!(
                &text[t.start..t.end],
                "return"
                    | "typeof"
                    | "case"
                    | "do"
                    | "else"
                    | "in"
                    | "of"
                    | "new"
                    | "delete"
                    | "void"
                    | "throw"
                    | "yield"
                    | "await"
            ),
            _ => false,
        },
    }
}

fn tokenize(text: &str) -> Vec<Token> {
    let b = text.as_bytes();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut newline = false;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            newline = true;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let end = skip_block_comment(b, i);
            newline |= b[i..end].contains(&b'\n');
            i = end;
            continue;
        }
        let start = i;
        let kind = if c == b'"' || c == b'\'' {
            i = skip_string(b, i);
            Kind::Str
        } else if c == b'`' {
            i = skip_template(b, i);
            Kind::Str
        } else if c == b'/' && regex_allowed(text, out.last()) {
            i = skip_regex(b, i);
            Kind::Str
        } else if is_word_byte(c) || c == b'#' {
            i += 1;
            while i < b.len() && is_word_byte(b[i]) {
                i += 1;
            }
            if c.is_ascii_digit() {
                Kind::Num
            } else {
                Kind::Word
            }
        } else {
            i += 1;
            Kind::Punct(c)
        };
        let end = i.min(b.len());
        out.push(Token {
            kind,
            start,
            end,
            newline,
        });
        newline = false;
    }
    out
}

/// The tokens of a text, with the text, to read them.
struct Tokens<'a> {
    text: &'a str,
    toks: &'a [Token],
}

impl Tokens<'_> {
    fn punct(&self, i: usize, c: u8) -> bool {
        self.toks.get(i).is_some_and(|t| t.kind == Kind::Punct(c))
    }

    fn word(&self, i: usize) -> Option<&str> {
        self.toks
            .get(i)
            .filter(|t| t.kind == Kind::Word)
            .map(|t| &self.text[t.start..t.end])
    }

    fn str(&self, i: usize) -> &str {
        let t = &self.toks[i];
        &self.text[t.start..t.end]
    }

    /// `>` that ends a `=>`.
    fn arrow(&self, i: usize) -> bool {
        self.punct(i, b'>')
            && i > 0
            && self.punct(i - 1, b'=')
            && self.toks[i - 1].end == self.toks[i].start
    }

    /// The index after the bracket that closes the one at `i`.
    fn after_match(&self, i: usize) -> usize {
        let mut depth = 0usize;
        let mut j = i;
        while j < self.toks.len() {
            match self.toks[j].kind {
                Kind::Punct(b'(' | b'[' | b'{') => depth += 1,
                Kind::Punct(b')' | b']' | b'}') => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return j + 1;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        self.toks.len()
    }

    /// The index after the `>` that closes the `<` at `i`.
    fn after_angles(&self, i: usize) -> usize {
        let mut depth = 0usize;
        let mut j = i;
        while j < self.toks.len() {
            match self.toks[j].kind {
                Kind::Punct(b'<') => depth += 1,
                Kind::Punct(b'>') if !self.arrow(j) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return j + 1;
                    }
                }
                Kind::Punct(b'(' | b'[' | b'{') => {
                    j = self.after_match(j);
                    continue;
                }
                Kind::Punct(b';' | b')' | b']' | b'}') => return j,
                _ => {}
            }
            j += 1;
        }
        self.toks.len()
    }

    /// The index after the decorator at `i`: `@a.b` and its arguments.
    fn after_decorator(&self, i: usize) -> usize {
        let mut k = i + 1;
        if self.word(k).is_some() {
            k += 1;
            while self.punct(k, b'.') && self.word(k + 1).is_some() {
                k += 2;
            }
        }
        if self.punct(k, b'(') {
            k = self.after_match(k);
        }
        k
    }

    /// The text of the tokens `from..to`, its blanks squashed.
    fn squashed(&self, from: usize, to: usize) -> String {
        if from >= to {
            return String::new();
        }
        squash(&self.text[self.toks[from].start..self.toks[to - 1].end])
    }

    /// A type goes on after the token `i`.
    fn continues(&self, i: usize) -> bool {
        match self.toks[i].kind {
            Kind::Punct(c) => b":|&,<=([.?".contains(&c) || self.arrow(i),
            Kind::Word => matches!(self.str(i), "keyof" | "typeof" | "extends" | "is" | "infer"),
            _ => false,
        }
    }

    /// A token that goes on with what comes before, at the start of a line.
    fn joins(&self, i: usize) -> bool {
        matches!(self.toks[i].kind, Kind::Punct(c) if b".?=+-*/|&,>:".contains(&c))
    }
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A class declaration or expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassDecl {
    pub name: Option<String>,
    /// The name of the base class and where it is written (`B` of `extends A.B<T>`). None for
    /// no base, or a base that is not a name (`extends mixin(A)`).
    pub base: Option<(String, usize)>,
    /// The `class` keyword.
    pub start: usize,
    /// The braces of the body.
    pub open: usize,
    pub close: usize,
}

/// The classes of a text, nested ones too, in the order they start.
pub fn classes(text: &str) -> Vec<ClassDecl> {
    let toks = tokenize(text);
    let t = Tokens { text, toks: &toks };
    let n = toks.len();
    let mut out = Vec::new();
    for i in 0..n {
        if t.word(i) != Some("class") || (i > 0 && t.punct(i - 1, b'.')) {
            continue;
        }
        if matches!(
            toks.get(i + 1).map(|t| t.kind),
            Some(Kind::Punct(
                b':' | b'(' | b'=' | b',' | b')' | b';' | b'?' | b'.' | b'}'
            ))
        ) {
            continue;
        }
        let mut j = i + 1;
        let mut name = None;
        if let Some(word) = t.word(j)
            && word != "extends"
            && word != "implements"
        {
            name = Some(word.to_string());
            j += 1;
        }
        if t.punct(j, b'<') {
            j = t.after_angles(j);
        }
        let mut base = None;
        if t.word(j) == Some("extends") {
            j += 1;
            if t.word(j).is_some() {
                let mut last = j;
                while t.punct(j + 1, b'.') && t.word(j + 2).is_some() {
                    j += 2;
                    last = j;
                }
                j += 1;
                if !t.punct(j, b'(') {
                    base = Some((t.str(last).to_string(), toks[last].start));
                }
            }
        }
        while j < n && !t.punct(j, b'{') {
            match toks[j].kind {
                Kind::Punct(b'(' | b'[') => j = t.after_match(j),
                Kind::Punct(b'<') => j = t.after_angles(j),
                Kind::Punct(b';' | b'}') => break,
                _ => j += 1,
            }
        }
        if t.punct(j, b'{') {
            let close = t.after_match(j) - 1;
            out.push(ClassDecl {
                name,
                base,
                start: toks[i].start,
                open: toks[j].start,
                close: toks.get(close).map_or(text.len(), |c| c.start),
            });
        }
    }
    out
}

/// The innermost class that `offset` is in, from its `class` keyword to its closing brace.
pub fn class_at(text: &str, offset: usize) -> Option<ClassDecl> {
    classes(text)
        .into_iter()
        .filter(|c| c.start <= offset && offset <= c.close)
        .max_by_key(|c| c.start)
}

/// The first class of that name.
pub fn find_class(text: &str, name: &str) -> Option<ClassDecl> {
    classes(text)
        .into_iter()
        .find(|c| c.name.as_deref() == Some(name))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MemberKind {
    /// A property, or anything that is not a method.
    #[default]
    Field,
    Method,
    Getter,
    Setter,
}

/// A parameter of a method.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Param {
    /// None for a destructuring pattern.
    pub name: Option<String>,
    pub rest: bool,
    pub optional: bool,
    pub default: bool,
    pub ty: Option<String>,
}

/// A member of a class body.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Member {
    /// As written: `foo`, `#foo`, `'foo-bar'`, `[Symbol.iterator]`.
    pub name: String,
    pub kind: MemberKind,
    pub is_static: bool,
    pub is_abstract: bool,
    /// `private` or `#private`.
    pub is_private: bool,
    /// `protected` or `public`, as written.
    pub access: Option<String>,
    pub is_async: bool,
    pub generator: bool,
    pub computed: bool,
    /// `<T>`, with its angles.
    pub type_params: Option<String>,
    pub params: Vec<Param>,
    pub ret: Option<String>,
    /// From its decorators or modifiers to its end.
    pub span: Range<usize>,
}

/// The members of the body of `class`, in their order.
pub fn members(text: &str, class: &ClassDecl) -> Vec<Member> {
    let toks = tokenize(text);
    let Some(open) = toks.iter().position(|t| t.start == class.open) else {
        return Vec::new();
    };
    let t = Tokens { text, toks: &toks };
    let b = t.after_match(open) - 1;
    let not_modifier = |k: usize| {
        k + 1 >= b
            || matches!(
                toks[k + 1].kind,
                Kind::Punct(b'(' | b'<' | b'=' | b';' | b':' | b'?' | b'!' | b'}' | b',')
            )
    };
    let mut out = Vec::new();
    let mut k = open + 1;
    while k < b {
        if t.punct(k, b';') {
            k += 1;
            continue;
        }
        let first = k;
        while t.punct(k, b'@') && k < b {
            k = t.after_decorator(k);
        }
        let mut m = Member::default();
        while k < b && t.word(k).is_some() && !not_modifier(k) {
            match t.str(k) {
                "static" => m.is_static = true,
                "abstract" => m.is_abstract = true,
                "private" => m.is_private = true,
                w @ ("protected" | "public") => m.access = Some(w.to_string()),
                "async" => m.is_async = true,
                "override" | "readonly" | "declare" | "accessor" => {}
                _ => break,
            }
            k += 1;
        }
        if m.is_static && t.punct(k, b'{') {
            k = t.after_match(k);
            continue;
        }
        if t.punct(k, b'*') {
            m.generator = true;
            k += 1;
        }
        if k < b && matches!(t.word(k), Some("get" | "set")) && !not_modifier(k) {
            m.kind = if t.str(k) == "get" {
                MemberKind::Getter
            } else {
                MemberKind::Setter
            };
            k += 1;
        }
        if k >= b {
            break;
        }
        match toks[k].kind {
            Kind::Word | Kind::Str | Kind::Num => {
                m.name = t.str(k).to_string();
                k += 1;
            }
            Kind::Punct(b'[') => {
                let end = t.after_match(k);
                m.name = t.squashed(k, end);
                m.computed = true;
                k = end;
            }
            _ => {
                k += 1;
                continue;
            }
        }
        m.is_private |= m.name.starts_with('#');
        if t.punct(k, b'?') || t.punct(k, b'!') {
            k += 1;
        }
        if t.punct(k, b'<') || t.punct(k, b'(') {
            if m.kind == MemberKind::Field {
                m.kind = MemberKind::Method;
            }
            if t.punct(k, b'<') {
                let end = t.after_angles(k);
                m.type_params = Some(t.squashed(k, end));
                k = end;
            }
            if t.punct(k, b'(') {
                let end = t.after_match(k);
                m.params = params(&t, k + 1, end.saturating_sub(1).max(k + 1));
                k = end;
            }
            if t.punct(k, b':') {
                k += 1;
                let from = k;
                while k < b {
                    let previous = k - 1;
                    if t.punct(k, b';') {
                        break;
                    }
                    if t.punct(k, b'{') && k > from && !t.continues(previous) {
                        break;
                    }
                    if toks[k].newline && k > from && !t.continues(previous) && !t.joins(k) {
                        break;
                    }
                    match toks[k].kind {
                        Kind::Punct(b'(' | b'[' | b'{') => k = t.after_match(k),
                        Kind::Punct(b'<') => k = t.after_angles(k),
                        _ => k += 1,
                    }
                }
                m.ret = Some(t.squashed(from, k.min(b)));
            }
            if t.punct(k, b'{') {
                k = t.after_match(k);
            } else if t.punct(k, b';') {
                k += 1;
            }
        } else {
            let name_end = k;
            while k < b {
                if t.punct(k, b';') {
                    k += 1;
                    break;
                }
                if toks[k].newline && k > name_end && !t.continues(k - 1) && !t.joins(k) {
                    break;
                }
                if toks[k].newline && k == name_end && !t.joins(k) {
                    break;
                }
                match toks[k].kind {
                    Kind::Punct(b'(' | b'[' | b'{') => k = t.after_match(k),
                    _ => k += 1,
                }
            }
        }
        let k_end = k.min(b).max(first + 1);
        m.span = toks[first].start..toks[k_end - 1].end;
        out.push(m);
        k = k_end;
    }
    out
}

/// The parameters of the tokens `from..to`, inside the parentheses.
fn params(t: &Tokens, from: usize, to: usize) -> Vec<Param> {
    let mut out = Vec::new();
    let mut k = from;
    while k < to {
        let mut end = k;
        while end < to && !t.punct(end, b',') {
            match t.toks[end].kind {
                Kind::Punct(b'(' | b'[' | b'{') => end = t.after_match(end),
                Kind::Punct(b'<') => end = t.after_angles(end).max(end + 1),
                _ => end += 1,
            }
        }
        let end = end.min(to);
        if end > k {
            out.push(param(t, k, end));
        }
        k = end + 1;
    }
    out
}

fn param(t: &Tokens, from: usize, to: usize) -> Param {
    let mut p = Param::default();
    let mut i = from;
    while t.punct(i, b'@') && i < to {
        i = t.after_decorator(i);
    }
    while i + 1 < to
        && matches!(
            t.word(i),
            Some("public" | "private" | "protected" | "readonly" | "override")
        )
        && (t.word(i + 1).is_some() || t.punct(i + 1, b'{') || t.punct(i + 1, b'['))
    {
        i += 1;
    }
    if t.punct(i, b'.') && t.punct(i + 1, b'.') && t.punct(i + 2, b'.') {
        p.rest = true;
        i += 3;
    }
    if let Some(word) = t.word(i) {
        p.name = Some(word.to_string());
        i += 1;
    } else if t.punct(i, b'{') || t.punct(i, b'[') {
        i = t.after_match(i);
    }
    if t.punct(i, b'?') {
        p.optional = true;
        i += 1;
    }
    if t.punct(i, b':') {
        i += 1;
        let start = i;
        while i < to && !(t.punct(i, b'=') && !t.arrow(i + 1)) {
            match t.toks[i].kind {
                Kind::Punct(b'(' | b'[' | b'{') => i = t.after_match(i),
                Kind::Punct(b'<') => i = t.after_angles(i).max(i + 1),
                _ => i += 1,
            }
        }
        p.ty = Some(t.squashed(start, i.min(to)));
    }
    p.default = t.punct(i, b'=');
    p
}

fn bare_name(name: &str) -> &str {
    name.trim_matches(|c| c == '\'' || c == '"')
}

fn accessor(kind: MemberKind) -> bool {
    matches!(kind, MemberKind::Getter | MemberKind::Setter)
}

/// A subclass may override it: a method or an accessor, not static, private, computed or the
/// constructor.
pub fn can_override(m: &Member) -> bool {
    m.kind != MemberKind::Field
        && !m.is_static
        && !m.is_private
        && !m.computed
        && bare_name(&m.name) != "constructor"
}

/// Two members of the same name, one hides the other (a getter and a setter go together).
fn clashes(a: &Member, b: &Member) -> bool {
    !a.is_static
        && !b.is_static
        && bare_name(&a.name) == bare_name(&b.name)
        && (a.kind == b.kind || !accessor(a.kind) || !accessor(b.kind))
}

/// The members of the base classes (`chain`, the closest first, with their names) that the
/// subclass of members `own` may override: the ones it does not write yet, nor a closer base,
/// each once (the first signature of an overloaded method).
pub fn overridable_members(
    own: &[Member],
    chain: &[(String, Vec<Member>)],
) -> Vec<(String, Member)> {
    let mut taken: Vec<&Member> = own.iter().collect();
    let mut out = Vec::new();
    for (class, list) in chain {
        for m in list {
            if can_override(m) && !taken.iter().any(|t| clashes(t, m)) {
                out.push((class.clone(), m.clone()));
            }
            taken.push(m);
        }
    }
    out
}

/// How the stubs are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StubStyle {
    /// TypeScript: types, type parameters and `protected` are kept.
    pub typed: bool,
    /// `override` is written (`noImplicitOverride` in TypeScript).
    pub override_keyword: bool,
}

/// The name of the dialog: `foo`, `get size`, `set size`.
pub fn display_name(m: &Member) -> String {
    match m.kind {
        MemberKind::Getter => format!("get {}", m.name),
        MemberKind::Setter => format!("set {}", m.name),
        _ => m.name.clone(),
    }
}

fn param_name(p: &Param, i: usize) -> String {
    p.name.clone().unwrap_or_else(|| format!("arg{i}"))
}

/// The parameters as the stub writes them: TypeScript keeps their types, and a parameter with
/// a default value becomes optional; JavaScript only has their names.
pub fn param_list(m: &Member, typed: bool) -> Vec<String> {
    m.params
        .iter()
        .enumerate()
        .filter(|(_, p)| typed || p.name.as_deref() != Some("this"))
        .map(|(i, p)| {
            let mut s = String::new();
            if p.rest {
                s.push_str("...");
            }
            s.push_str(&param_name(p, i));
            if typed {
                if !p.rest && (p.optional || p.default) && p.name.as_deref() != Some("this") {
                    s.push('?');
                }
                if let Some(ty) = &p.ty {
                    s.push_str(": ");
                    s.push_str(ty);
                }
            }
            s
        })
        .collect()
}

/// The arguments that give the parameters to `super`.
pub fn arguments(m: &Member) -> Vec<String> {
    m.params
        .iter()
        .enumerate()
        .filter(|(_, p)| p.name.as_deref() != Some("this"))
        .map(|(i, p)| {
            let name = param_name(p, i);
            if p.rest { format!("...{name}") } else { name }
        })
        .collect()
}

/// `super.foo` or `super['foo-bar']`.
fn super_access(name: &str) -> String {
    let identifier = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$');
    if identifier {
        format!("super.{name}")
    } else {
        format!("super[{name}]")
    }
}

/// The lines of the stub of `m`, unindented, its body indented by `unit`.
pub fn stub(m: &Member, style: StubStyle, unit: &str) -> Vec<String> {
    let mut sig = String::new();
    if style.typed
        && let Some(access) = &m.access
    {
        sig.push_str(access);
        sig.push(' ');
    }
    if style.override_keyword {
        sig.push_str("override ");
    }
    if m.is_async {
        sig.push_str("async ");
    }
    if m.generator {
        sig.push('*');
    }
    match m.kind {
        MemberKind::Getter => sig.push_str("get "),
        MemberKind::Setter => sig.push_str("set "),
        _ => {}
    }
    sig.push_str(&m.name);
    if style.typed
        && let Some(params) = &m.type_params
    {
        sig.push_str(params);
    }
    sig.push('(');
    sig.push_str(&param_list(m, style.typed).join(", "));
    sig.push(')');
    if style.typed
        && let Some(ret) = &m.ret
    {
        sig.push_str(": ");
        sig.push_str(ret);
    }
    sig.push_str(" {");
    let target = super_access(&m.name);
    let body = if m.is_abstract {
        "throw new Error(\"Method not implemented.\");".to_string()
    } else {
        match m.kind {
            MemberKind::Getter => format!("return {target};"),
            MemberKind::Setter => {
                let value = arguments(m).into_iter().next().unwrap_or("value".into());
                format!("{target} = {};", value.trim_start_matches("..."))
            }
            _ => {
                let call = format!("{target}({})", arguments(m).join(", "));
                if m.generator {
                    format!("yield* {call};")
                } else if style.typed && m.ret.as_deref().map(str::trim) == Some("void") {
                    format!("{call};")
                } else {
                    format!("return {call};")
                }
            }
        }
    };
    vec![sig, format!("{unit}{body}"), "}".to_string()]
}

/// The indentation step of a text: a tab, or the smallest indentation of its lines (4 when none).
pub fn indent_unit(text: &str) -> String {
    let mut smallest: Option<usize> = None;
    for line in text.lines() {
        let rest = line.trim_start();
        if rest.is_empty() || rest.starts_with('*') {
            continue;
        }
        let blank = &line[..line.len() - rest.len()];
        if blank.starts_with('\t') {
            return "\t".into();
        }
        if !blank.is_empty() {
            smallest = Some(smallest.map_or(blank.len(), |s| s.min(blank.len())));
        }
    }
    " ".repeat(smallest.unwrap_or(4).min(8))
}

/// The indentation of the line `offset` is in.
pub fn line_indent(text: &str, offset: usize) -> &str {
    let offset = offset.min(text.len());
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[start..];
    let rest = line.trim_start_matches([' ', '\t']);
    &line[..line.len() - rest.len()]
}

/// Where the stubs go and what is written there: after the member the caret is in or follows,
/// or first in the body when the caret is above the members; a blank line between members.
pub fn insertion(
    text: &str,
    class: &ClassDecl,
    own: &[Member],
    cursor: usize,
    stubs: &[Vec<String>],
    unit: &str,
) -> (Range<usize>, String) {
    let body = class.open + 1;
    let inside = own
        .iter()
        .find(|m| m.span.start < cursor && cursor < m.span.end);
    let at = match inside {
        Some(m) => m.span.end,
        None if cursor > class.close || cursor < class.open => {
            own.last().map_or(body, |m| m.span.end)
        }
        None => own
            .iter()
            .filter(|m| m.span.end <= cursor)
            .map(|m| m.span.end)
            .max()
            .unwrap_or(body),
    };
    let class_indent = line_indent(text, class.start).to_string();
    let starts_line = |offset: usize| {
        text[..offset]
            .rsplit('\n')
            .next()
            .is_some_and(|b| b.trim().is_empty())
    };
    let indent = own
        .first()
        .filter(|m| starts_line(m.span.start))
        .map_or_else(
            || format!("{class_indent}{unit}"),
            |m| line_indent(text, m.span.start).to_string(),
        );
    let written: Vec<String> = stubs
        .iter()
        .map(|lines| {
            lines
                .iter()
                .map(|l| {
                    if l.is_empty() {
                        String::new()
                    } else {
                        format!("{indent}{l}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    let mut new_text = String::from(if at == body { "\n" } else { "\n\n" });
    new_text.push_str(&written.join("\n\n"));
    let rest = &text[at..];
    let same_line = rest.split('\n').next().unwrap_or("");
    let blanks = same_line.len() - same_line.trim_start().len();
    let next = same_line.trim_start().chars().next();
    let mut end = at;
    match next {
        Some('}') => {
            new_text.push('\n');
            new_text.push_str(&class_indent);
            end += blanks;
        }
        Some(_) => {
            new_text.push_str("\n\n");
            new_text.push_str(&indent);
            end += blanks;
        }
        None if at == body && rest.trim_start().chars().next() != Some('}') => new_text.push('\n'),
        None => {}
    }
    (at..end, new_text)
}

/// A `tsconfig.json`, its comments and trailing commas taken out, as JSON reads it.
pub fn strip_jsonc(text: &str) -> String {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            '"' => {
                out.push('"');
                i += 1;
                while i < b.len() && b[i] != '"' {
                    if b[i] == '\\' && i + 1 < b.len() {
                        out.push(b[i]);
                        i += 1;
                    }
                    out.push(b[i]);
                    i += 1;
                }
                if i < b.len() {
                    out.push('"');
                    i += 1;
                }
            }
            '/' if b.get(i + 1) == Some(&'/') => {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
            }
            '/' if b.get(i + 1) == Some(&'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(b.len());
            }
            ',' => {
                let mut j = i + 1;
                let next = loop {
                    match b.get(j) {
                        Some(c) if c.is_whitespace() => j += 1,
                        Some('/') if b.get(j + 1) == Some(&'/') => {
                            while j < b.len() && b[j] != '\n' {
                                j += 1;
                            }
                        }
                        Some('/') if b.get(j + 1) == Some(&'*') => {
                            j += 2;
                            while j + 1 < b.len() && !(b[j] == '*' && b[j + 1] == '/') {
                                j += 1;
                            }
                            j += 2;
                        }
                        other => break other.copied(),
                    }
                };
                if !matches!(next, Some('}' | ']')) {
                    out.push(',');
                }
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// What a `tsconfig.json` says of `compilerOptions.noImplicitOverride` (None when it does not
/// say), and the configurations it extends, in their order.
pub fn tsconfig_settings(text: &str) -> (Option<bool>, Vec<String>) {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&strip_jsonc(text)) else {
        return (None, Vec::new());
    };
    let flag = json["compilerOptions"]["noImplicitOverride"].as_bool();
    let extends = match &json["extends"] {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Array(list) => list
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    };
    (flag, extends)
}

#[cfg(test)]
#[path = "../../../test/languages/javascript/overrides/tests.rs"]
mod tests;
