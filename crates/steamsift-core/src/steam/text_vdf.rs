//! Parser for Steam's text KeyValues files (`loginusers.vdf`, `localconfig.vdf`).
//!
//! Grammar: `"key" "value"` or `"key" { ... }`; quoted strings with `\\`, `\"`, `\n`, `\t`
//! escapes; unquoted tokens; `//` comments; `[$CONDITION]` suffixes are ignored.
//! Values are parsed into the same [`Kv`] tree as the binary format.

use super::appinfo::Kv;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum TextVdfError {
    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("text VDF: {message} at line {line}")]
    Syntax { message: &'static str, line: usize },
}

/// Reads and parses a text VDF file. The root is an object holding the top-level pairs.
pub fn read_text_vdf(path: &Path) -> Result<Kv, TextVdfError> {
    let bytes = std::fs::read(path).map_err(|source| TextVdfError::Io {
        path: path.to_owned(),
        source,
    })?;
    parse_text_vdf(&String::from_utf8_lossy(&bytes))
}

/// Parses text VDF.
pub fn parse_text_vdf(text: &str) -> Result<Kv, TextVdfError> {
    let mut lexer = Lexer {
        chars: text.chars().peekable(),
        line: 1,
    };
    let children = parse_object(&mut lexer, true, 0)?;
    Ok(Kv::Object(children))
}

#[derive(Debug, PartialEq)]
enum Token {
    Str(String),
    Open,
    Close,
}

struct Lexer<I: Iterator<Item = char>> {
    chars: std::iter::Peekable<I>,
    line: usize,
}

impl<I: Iterator<Item = char>> Lexer<I> {
    fn error(&self, message: &'static str) -> TextVdfError {
        TextVdfError::Syntax {
            message,
            line: self.line,
        }
    }

    fn next_token(&mut self) -> Result<Option<Token>, TextVdfError> {
        loop {
            let Some(&c) = self.chars.peek() else {
                return Ok(None);
            };
            match c {
                '\n' => {
                    self.line += 1;
                    self.chars.next();
                }
                c if c.is_whitespace() || c == '\u{feff}' => {
                    self.chars.next();
                }
                '/' => {
                    self.chars.next();
                    if self.chars.peek() == Some(&'/') {
                        for c in self.chars.by_ref() {
                            if c == '\n' {
                                self.line += 1;
                                break;
                            }
                        }
                    } else {
                        return Err(self.error("unexpected '/'"));
                    }
                }
                '[' => {
                    // `[$WIN32]` conditions: skipped, the pair is kept.
                    for c in self.chars.by_ref() {
                        if c == ']' {
                            break;
                        }
                    }
                }
                '{' => {
                    self.chars.next();
                    return Ok(Some(Token::Open));
                }
                '}' => {
                    self.chars.next();
                    return Ok(Some(Token::Close));
                }
                '"' => {
                    self.chars.next();
                    return self.quoted().map(|s| Some(Token::Str(s)));
                }
                _ => {
                    let mut s = String::new();
                    while let Some(&c) = self.chars.peek() {
                        if c.is_whitespace() || matches!(c, '{' | '}' | '"') {
                            break;
                        }
                        s.push(c);
                        self.chars.next();
                    }
                    return Ok(Some(Token::Str(s)));
                }
            }
        }
    }

    fn quoted(&mut self) -> Result<String, TextVdfError> {
        let mut s = String::new();
        loop {
            match self.chars.next() {
                None => return Err(self.error("unterminated string")),
                Some('"') => return Ok(s),
                Some('\\') => match self.chars.next() {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push('\t'),
                    Some(other) => s.push(other),
                    None => return Err(self.error("unterminated string")),
                },
                Some(c) => {
                    if c == '\n' {
                        self.line += 1;
                    }
                    s.push(c);
                }
            }
        }
    }
}

/// Real files nest about 8 levels; the limit stops a damaged file from overflowing the stack.
const MAX_DEPTH: usize = 64;

fn parse_object<I: Iterator<Item = char>>(
    lexer: &mut Lexer<I>,
    top_level: bool,
    depth: usize,
) -> Result<Vec<(String, Kv)>, TextVdfError> {
    if depth > MAX_DEPTH {
        return Err(lexer.error("objects are nested too deep"));
    }
    let mut children = Vec::new();
    loop {
        let key = match lexer.next_token()? {
            None if top_level => return Ok(children),
            None => return Err(lexer.error("missing '}'")),
            Some(Token::Close) if !top_level => return Ok(children),
            Some(Token::Close) => return Err(lexer.error("unexpected '}'")),
            Some(Token::Open) => return Err(lexer.error("expected a key, found '{'")),
            Some(Token::Str(key)) => key,
        };
        let value = match lexer.next_token()? {
            Some(Token::Str(v)) => Kv::Str(v),
            Some(Token::Open) => Kv::Object(parse_object(lexer, false, depth + 1)?),
            _ => return Err(lexer.error("expected a value")),
        };
        children.push((key, value));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_objects_escapes_and_comments() {
        let text = "\u{feff}// comment\n\"users\"\n{\n\t\"123\"\n\t{\n\t\t\"PersonaName\"\t\t\"Ra\\\"iju ığüş\"\n\t\t\"timestamp\"\t\"17\"\n\t}\n\tbare value [$WIN32]\n}\n";
        let root = parse_text_vdf(text).unwrap();
        let user = root.path_ci(&["users", "123"]).unwrap();
        assert_eq!(
            user.get("PersonaName").and_then(Kv::as_str),
            Some("Ra\"iju ığüş")
        );
        assert_eq!(user.get_ci("TIMESTAMP").and_then(Kv::as_i64), Some(17));
        assert_eq!(
            root.path_ci(&["users", "bare"]).and_then(Kv::as_str),
            Some("value")
        );
    }

    #[test]
    fn reports_errors_with_line_numbers() {
        let err = parse_text_vdf("\"a\"\n{\n\"b\" \"c\"\n").unwrap_err();
        assert!(matches!(err, TextVdfError::Syntax { line: 4, .. }), "{err}");
        assert!(parse_text_vdf("\"a\" \"unterminated").is_err());
        assert!(parse_text_vdf("}").is_err());
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_crash() {
        let text = "\"a\" {".repeat(10_000);
        assert!(parse_text_vdf(&text).is_err());
    }
}
