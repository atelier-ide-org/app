//! Reading the command of a run configuration: its words, as a shell would cut them, and the
//! variables it sets before the program (`RUST_LOG=debug cargo run`).

/// A command cut into words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Line {
    /// The folder the command goes to first (`cd 'web' && npm start`).
    pub dir: Option<String>,
    /// The `NAME=value` written before the program.
    pub env: Vec<(String, String)>,
    /// The program and its arguments.
    pub words: Vec<String>,
}

impl Line {
    /// The name of the program: see [`name`].
    pub fn program(&self) -> String {
        self.words.first().map(|w| name(w)).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    /// What only a shell understands: `;`, `&&`, `|`, `>`…
    Operator(String),
}

/// Reads `command` as the terminal of this system would: PowerShell on Windows, a POSIX shell
/// elsewhere. The error is a message for the user.
pub fn parse(command: &str) -> Result<Line, String> {
    parse_as(command, cfg!(windows))
}

/// Reads a command: its folder, its variables and its words. It is a single program, at most
/// after a change of folder (`cd dir &&`, `Set-Location dir;`): the IDE writes such commands.
pub fn parse_as(command: &str, powershell: bool) -> Result<Line, String> {
    let mut tokens = tokens(command, powershell)?;
    let mut line = Line::default();
    if let Some((dir, length)) = change_of_folder(&tokens) {
        line.dir = Some(dir);
        tokens.drain(..length);
    }
    // The call operator of PowerShell: `& 'cargo' 'run'`.
    if powershell && tokens.first() == Some(&Token::Operator("&".into())) {
        tokens.remove(0);
    }
    let mut words = Vec::new();
    for token in tokens {
        match token {
            Token::Word(word) => words.push(word),
            Token::Operator(word) => return Err(trf!("debugging.adapters.shell", word = word)),
        }
    }
    let mut words = words.into_iter().peekable();
    while let Some((name, value)) = words.peek().and_then(|w| assignment(w)) {
        line.env.push((name.to_string(), value.to_string()));
        words.next();
    }
    line.words = words.collect();
    Ok(line)
}

/// The folder of a leading `cd dir &&` or `Set-Location -LiteralPath dir;`, and how many
/// tokens it takes.
fn change_of_folder(tokens: &[Token]) -> Option<(String, usize)> {
    let word = |index: usize| match tokens.get(index) {
        Some(Token::Word(word)) => Some(word.as_str()),
        _ => None,
    };
    let command = word(0)?.to_lowercase();
    if !matches!(command.as_str(), "cd" | "chdir" | "set-location" | "sl") {
        return None;
    }
    let option = word(1).is_some_and(|w| {
        let w = w.to_lowercase();
        w == "-literalpath" || w == "-path"
    });
    let at = 1 + usize::from(option);
    let dir = word(at)?.to_string();
    match tokens.get(at + 1) {
        Some(Token::Operator(o)) if o == ";" || o == "&&" => Some((dir, at + 2)),
        _ => None,
    }
}

/// Cuts a command into words: quotes keep spaces and operators. PowerShell escapes with a
/// backtick and doubles a quote inside quotes; a POSIX shell escapes with `\`, which is kept
/// here unless a quote or a space follows, for the paths of Windows.
fn tokens(command: &str, powershell: bool) -> Result<Vec<Token>, String> {
    let open_quote = || tr!("debugging.adapters.open_quote").to_string();
    let mut tokens = Vec::new();
    let mut word = String::new();
    // A word is started by a quote too: `""` is a word.
    let mut started = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                started = true;
                loop {
                    match chars.next().ok_or_else(open_quote)? {
                        '"' if powershell && chars.peek() == Some(&'"') => {
                            word.extend(chars.next());
                        }
                        '"' => break,
                        '`' if powershell => word.extend(chars.next()),
                        '\\' if !powershell && matches!(chars.peek(), Some('"' | '\\')) => {
                            word.extend(chars.next());
                        }
                        c => word.push(c),
                    }
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next().ok_or_else(open_quote)? {
                        '\'' if powershell && chars.peek() == Some(&'\'') => {
                            word.extend(chars.next());
                        }
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '`' if powershell => {
                started = true;
                word.extend(chars.next());
            }
            '\\' if !powershell && matches!(chars.peek(), Some('"' | '\'' | ' ')) => {
                started = true;
                word.extend(chars.next());
            }
            ';' | '&' | '|' | '<' | '>' => {
                if std::mem::take(&mut started) {
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                }
                let mut operator = String::from(c);
                if matches!(c, '&' | '|' | '>') && chars.peek() == Some(&c) {
                    operator.extend(chars.next());
                }
                tokens.push(Token::Operator(operator));
            }
            c if c.is_whitespace() => {
                if std::mem::take(&mut started) {
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        tokens.push(Token::Word(word));
    }
    Ok(tokens)
}

/// The two sides of a `NAME=value` word.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    let valid = (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then_some((name, value))
}

/// The name of a program as it is compared: without its folder nor its `.exe` or `.cmd`, in
/// lower case (`C:\tools\Node.EXE` is `node`).
pub fn name(word: &str) -> String {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let lower = file.to_lowercase();
    for extension in [".exe", ".cmd", ".bat"] {
        if let Some(stem) = lower.strip_suffix(extension) {
            return stem.to_string();
        }
    }
    lower
}

/// The words before the first `--`, and those after it.
pub fn split_at_separator(words: &[String]) -> (&[String], &[String]) {
    match words.iter().position(|w| w == "--") {
        Some(index) => (&words[..index], &words[index + 1..]),
        None => (words, &[]),
    }
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/command_tests.rs"]
mod tests;
