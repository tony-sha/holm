use crate::error::ExprError;
use crate::value::normalize_float;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TokenKind {
    Int(i64),
    Float(f64),
    Text(String),
    Bool(bool),
    Null,
    Ident(String),
    LParen,
    RParen,
    Comma,
    Dot,
    Question,
    Colon,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    EqEq,
    BangEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Token {
    pub kind: TokenKind,
    pub position: usize,
}

pub(crate) fn tokenize(input: &str) -> Result<Vec<Token>, ExprError> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        let start = i;
        match b {
            b'(' => {
                tokens.push(Token {
                    kind: TokenKind::LParen,
                    position: start,
                });
                i += 1;
            }
            b')' => {
                tokens.push(Token {
                    kind: TokenKind::RParen,
                    position: start,
                });
                i += 1;
            }
            b',' => {
                tokens.push(Token {
                    kind: TokenKind::Comma,
                    position: start,
                });
                i += 1;
            }
            b'.' => {
                tokens.push(Token {
                    kind: TokenKind::Dot,
                    position: start,
                });
                i += 1;
            }
            b'?' => {
                tokens.push(Token {
                    kind: TokenKind::Question,
                    position: start,
                });
                i += 1;
            }
            b':' => {
                tokens.push(Token {
                    kind: TokenKind::Colon,
                    position: start,
                });
                i += 1;
            }
            b'+' => {
                tokens.push(Token {
                    kind: TokenKind::Plus,
                    position: start,
                });
                i += 1;
            }
            b'-' => {
                tokens.push(Token {
                    kind: TokenKind::Minus,
                    position: start,
                });
                i += 1;
            }
            b'*' => {
                tokens.push(Token {
                    kind: TokenKind::Star,
                    position: start,
                });
                i += 1;
            }
            b'/' => {
                tokens.push(Token {
                    kind: TokenKind::Slash,
                    position: start,
                });
                i += 1;
            }
            b'%' => {
                tokens.push(Token {
                    kind: TokenKind::Percent,
                    position: start,
                });
                i += 1;
            }
            b'!' => {
                if i + 1 < len && bytes[i + 1] == b'=' {
                    tokens.push(Token {
                        kind: TokenKind::BangEq,
                        position: start,
                    });
                    i += 2;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Bang,
                        position: start,
                    });
                    i += 1;
                }
            }
            b'=' => {
                if i + 1 < len && bytes[i + 1] == b'=' {
                    tokens.push(Token {
                        kind: TokenKind::EqEq,
                        position: start,
                    });
                    i += 2;
                } else {
                    return Err(ExprError::Lex {
                        message: "unexpected `=`; use `==` for equality".to_string(),
                        position: start,
                    });
                }
            }
            b'<' => {
                if i + 1 < len && bytes[i + 1] == b'=' {
                    tokens.push(Token {
                        kind: TokenKind::Le,
                        position: start,
                    });
                    i += 2;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Lt,
                        position: start,
                    });
                    i += 1;
                }
            }
            b'>' => {
                if i + 1 < len && bytes[i + 1] == b'=' {
                    tokens.push(Token {
                        kind: TokenKind::Ge,
                        position: start,
                    });
                    i += 2;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Gt,
                        position: start,
                    });
                    i += 1;
                }
            }
            b'&' => {
                if i + 1 < len && bytes[i + 1] == b'&' {
                    tokens.push(Token {
                        kind: TokenKind::AndAnd,
                        position: start,
                    });
                    i += 2;
                } else {
                    return Err(ExprError::Lex {
                        message: "unexpected `&`; use `&&` for logical AND".to_string(),
                        position: start,
                    });
                }
            }
            b'|' => {
                if i + 1 < len && bytes[i + 1] == b'|' {
                    tokens.push(Token {
                        kind: TokenKind::OrOr,
                        position: start,
                    });
                    i += 2;
                } else {
                    return Err(ExprError::Lex {
                        message: "unexpected `|`; use `||` for logical OR".to_string(),
                        position: start,
                    });
                }
            }
            b'"' | b'\'' => {
                let (s, next_i) = lex_string(input, i)?;
                tokens.push(Token {
                    kind: TokenKind::Text(s),
                    position: start,
                });
                i = next_i;
            }
            b'0'..=b'9' => {
                let (kind, next_i) = lex_number(input, i)?;
                tokens.push(Token {
                    kind,
                    position: start,
                });
                i = next_i;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                i += 1;
                while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &input[start..i];
                let kind = match word {
                    "true" => TokenKind::Bool(true),
                    "false" => TokenKind::Bool(false),
                    "null" => TokenKind::Null,
                    _ => TokenKind::Ident(word.to_string()),
                };
                tokens.push(Token {
                    kind,
                    position: start,
                });
            }
            _ => {
                let ch = input[i..].chars().next().unwrap_or('?');
                return Err(ExprError::Lex {
                    message: format!("unexpected character `{ch}`"),
                    position: start,
                });
            }
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        position: len,
    });
    Ok(tokens)
}

fn lex_string(input: &str, start: usize) -> Result<(String, usize), ExprError> {
    let bytes = input.as_bytes();
    let quote = bytes[start];
    let mut i = start + 1;
    let mut out = String::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b == quote {
            return Ok((out, i + 1));
        }
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return Err(ExprError::Lex {
                    message: "unterminated escape sequence in string literal".to_string(),
                    position: start,
                });
            }
            let esc = match bytes[i] {
                b'\\' => '\\',
                b'"' => '"',
                b'\'' => '\'',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'0' => '\0',
                other => {
                    return Err(ExprError::Lex {
                        message: format!("unknown escape sequence `\\{}`", other as char),
                        position: i,
                    });
                }
            };
            out.push(esc);
            i += 1;
        } else {
            let ch = input[i..].chars().next().ok_or_else(|| ExprError::Lex {
                message: "invalid UTF-8 in string literal".to_string(),
                position: i,
            })?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    Err(ExprError::Lex {
        message: "unterminated string literal".to_string(),
        position: start,
    })
}

fn lex_number(input: &str, start: usize) -> Result<(TokenKind, usize), ExprError> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = start;
    let mut is_float = false;

    while i < len && bytes[i].is_ascii_digit() {
        i += 1;
    }

    if i < len && bytes[i] == b'.' {
        if i + 1 >= len || !bytes[i + 1].is_ascii_digit() {
            return Err(ExprError::Lex {
                message: "decimal point must be followed by digits".to_string(),
                position: i,
            });
        }
        is_float = true;
        i += 1;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }

    if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
        is_float = true;
        i += 1;
        if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        if i >= len || !bytes[i].is_ascii_digit() {
            return Err(ExprError::Lex {
                message: "exponent must contain digits".to_string(),
                position: i,
            });
        }
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }

    if i < len && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        return Err(ExprError::Lex {
            message: "invalid trailing character in number literal".to_string(),
            position: i,
        });
    }

    let raw = &input[start..i];
    if is_float {
        let val = raw.parse::<f64>().map_err(|_| ExprError::Lex {
            message: format!("invalid float literal `{raw}`"),
            position: start,
        })?;
        let val = normalize_float(val).map_err(|_| ExprError::Lex {
            message: format!("float literal `{raw}` overflows finite f64"),
            position: start,
        })?;
        Ok((TokenKind::Float(val), i))
    } else {
        let val = raw.parse::<i64>().map_err(|_| ExprError::Lex {
            message: format!("integer literal `{raw}` out of i64 range"),
            position: start,
        })?;
        Ok((TokenKind::Int(val), i))
    }
}
