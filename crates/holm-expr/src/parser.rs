use crate::ast::{BinaryOp, Expr, PathRef, UnaryOp, MAX_AST_DEPTH};
use crate::builtins::validate_call;
use crate::error::ExprError;
use crate::lexer::{tokenize, Token, TokenKind};
use crate::value::ExprValue;

const MAX_PARSE_RECURSION: usize = MAX_AST_DEPTH * 2;

/// A parsed segment of a Holm string template.
#[derive(Debug, Clone, PartialEq)]
pub enum TemplatePart {
    Literal(String),
    Expr(Expr),
}

/// Parses a standalone Holm expression string and enforces AST safety budgets.
pub fn parse_expr(input: &str) -> Result<Expr, ExprError> {
    let tokens = tokenize(input)?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        recursion_depth: 0,
    };
    let expr = parser.parse_ternary()?;
    if parser.peek().kind != TokenKind::Eof {
        let tok = parser.peek();
        return Err(ExprError::Parse {
            message: format!("unexpected trailing token `{:?}`", tok.kind),
            position: tok.position,
        });
    }
    let _ = expr.validate_budget()?;
    Ok(expr)
}

/// Parses an `"expr(...)"`-prefixed string, returning `Ok(None)` if the input does not use that prefix.
pub fn parse_prefixed_expr(input: &str) -> Result<Option<Expr>, ExprError> {
    let trimmed = input.trim();
    if !trimmed.starts_with("expr(") {
        return Ok(None);
    }

    let bytes = trimmed.as_bytes();
    let mut depth = 0usize;
    let mut i = 4usize; // points at '(' of "expr("
    let mut in_quote: Option<u8> = None;
    let mut close_idx: Option<usize> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }

        match b {
            b'"' | b'\'' => in_quote = Some(b),
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    close_idx = Some(i);
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let close = close_idx.ok_or_else(|| ExprError::Parse {
        message: "unclosed `expr(...)` wrapper".to_string(),
        position: 0,
    })?;

    if close + 1 != bytes.len() {
        return Err(ExprError::Parse {
            message: "unexpected trailing characters after `expr(...)`".to_string(),
            position: close + 1,
        });
    }

    let inner = &trimmed[5..close];
    if inner.trim().is_empty() {
        return Err(ExprError::Parse {
            message: "empty expression inside `expr(...)`".to_string(),
            position: 5,
        });
    }

    Ok(Some(parse_expr(inner)?))
}

/// Parses either an `"expr(...)"` string or a `"text {{expr}} text"` template into parts.
pub fn parse_template(template: &str) -> Result<Vec<TemplatePart>, ExprError> {
    if let Some(expr) = parse_prefixed_expr(template)? {
        return Ok(vec![TemplatePart::Expr(expr)]);
    }

    let mut parts = Vec::new();
    let bytes = template.as_bytes();
    let len = bytes.len();
    let mut cursor = 0usize;
    let mut lit_start = 0usize;

    while cursor < len {
        if cursor + 1 < len && bytes[cursor] == b'{' && bytes[cursor + 1] == b'{' {
            if cursor > lit_start {
                parts.push(TemplatePart::Literal(
                    template[lit_start..cursor].to_string(),
                ));
            }
            let expr_start = cursor + 2;
            let expr_end = find_template_close(template, expr_start)?;
            let expr_str = &template[expr_start..expr_end];
            if expr_str.trim().is_empty() {
                return Err(ExprError::Parse {
                    message: "empty interpolation `{{}}`".to_string(),
                    position: cursor,
                });
            }
            let expr = parse_expr(expr_str)?;
            parts.push(TemplatePart::Expr(expr));
            cursor = expr_end + 2;
            lit_start = cursor;
        } else if cursor + 1 < len && bytes[cursor] == b'}' && bytes[cursor + 1] == b'}' {
            return Err(ExprError::Parse {
                message: "unmatched closing `}}` in template".to_string(),
                position: cursor,
            });
        } else {
            let ch = template[cursor..]
                .chars()
                .next()
                .ok_or_else(|| ExprError::Parse {
                    message: "invalid UTF-8 in template".to_string(),
                    position: cursor,
                })?;
            cursor += ch.len_utf8();
        }
    }

    if lit_start < len {
        parts.push(TemplatePart::Literal(template[lit_start..len].to_string()));
    }

    Ok(parts)
}

fn find_template_close(template: &str, start: usize) -> Result<usize, ExprError> {
    let bytes = template.as_bytes();
    let len = bytes.len();
    let mut i = start;
    let mut in_quote: Option<u8> = None;

    while i < len {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }

        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            i += 1;
            continue;
        }

        if i + 1 < len && b == b'}' && bytes[i + 1] == b'}' {
            return Ok(i);
        }

        let ch = template[i..]
            .chars()
            .next()
            .ok_or_else(|| ExprError::Parse {
                message: "invalid UTF-8 in template interpolation".to_string(),
                position: i,
            })?;
        i += ch.len_utf8();
    }

    Err(ExprError::Parse {
        message: "unclosed `{{` interpolation in template".to_string(),
        position: start.saturating_sub(2),
    })
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    recursion_depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn enter_recursion(&mut self) -> Result<(), ExprError> {
        self.recursion_depth += 1;
        if self.recursion_depth > MAX_PARSE_RECURSION {
            return Err(ExprError::BudgetExceeded {
                kind: "ast_depth",
                limit: MAX_AST_DEPTH,
                actual: self.recursion_depth,
            });
        }
        Ok(())
    }

    fn exit_recursion(&mut self) {
        self.recursion_depth = self.recursion_depth.saturating_sub(1);
    }

    fn parse_ternary(&mut self) -> Result<Expr, ExprError> {
        self.enter_recursion()?;
        let res = self.parse_ternary_inner();
        self.exit_recursion();
        res
    }

    fn parse_ternary_inner(&mut self) -> Result<Expr, ExprError> {
        let cond = self.parse_or()?;
        if self.peek().kind == TokenKind::Question {
            self.advance();
            let then_expr = self.parse_ternary()?;
            let colon = self.peek();
            if colon.kind != TokenKind::Colon {
                return Err(ExprError::Parse {
                    message: "expected `:` in ternary expression".to_string(),
                    position: colon.position,
                });
            }
            self.advance();
            let else_expr = self.parse_ternary()?;
            Ok(Expr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
            })
        } else {
            Ok(cond)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_and()?;
        while self.peek().kind == TokenKind::OrOr {
            self.advance();
            let right = self.parse_and()?;
            left = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_equality()?;
        while self.peek().kind == TokenKind::AndAnd {
            self.advance();
            let right = self.parse_equality()?;
            left = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_comparison()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::BangEq => BinaryOp::Ne,
                _ => break,
            };
            self.advance();
            let right = self.parse_comparison()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_additive()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::Le => BinaryOp::Le,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::Ge => BinaryOp::Ge,
                _ => break,
            };
            self.advance();
            let right = self.parse_additive()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Mod,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ExprError> {
        self.enter_recursion()?;
        let res = match self.peek().kind {
            TokenKind::Minus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(expr),
                })
            }
            TokenKind::Plus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Pos,
                    expr: Box::new(expr),
                })
            }
            TokenKind::Bang => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(expr),
                })
            }
            _ => self.parse_primary(),
        };
        self.exit_recursion();
        res
    }

    fn parse_primary(&mut self) -> Result<Expr, ExprError> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Int(n) => Ok(Expr::Literal(ExprValue::Int(n))),
            TokenKind::Float(f) => Ok(Expr::Literal(ExprValue::Float(f))),
            TokenKind::Text(s) => Ok(Expr::Literal(ExprValue::Text(s))),
            TokenKind::Bool(b) => Ok(Expr::Literal(ExprValue::Bool(b))),
            TokenKind::Null => Ok(Expr::Literal(ExprValue::Null)),
            TokenKind::LParen => {
                let inner = self.parse_ternary()?;
                let close = self.peek();
                if close.kind != TokenKind::RParen {
                    return Err(ExprError::Parse {
                        message: "expected closing `)`".to_string(),
                        position: close.position,
                    });
                }
                self.advance();
                Ok(inner)
            }
            TokenKind::Ident(first) => {
                if self.peek().kind == TokenKind::LParen {
                    self.advance(); // consume '('
                    let mut args = Vec::new();
                    if self.peek().kind != TokenKind::RParen {
                        loop {
                            args.push(self.parse_ternary()?);
                            match self.peek().kind {
                                TokenKind::Comma => {
                                    self.advance();
                                }
                                TokenKind::RParen => break,
                                _ => {
                                    let next = self.peek();
                                    return Err(ExprError::Parse {
                                        message: "expected `,` or `)` in function arguments"
                                            .to_string(),
                                        position: next.position,
                                    });
                                }
                            }
                        }
                    }
                    self.advance(); // consume ')'
                    let _ = validate_call(&first, args.len())?;
                    Ok(Expr::Call { name: first, args })
                } else {
                    let mut segments = vec![first];
                    while self.peek().kind == TokenKind::Dot {
                        self.advance();
                        let next = self.advance();
                        match next.kind {
                            TokenKind::Ident(seg) => segments.push(seg),
                            _ => {
                                return Err(ExprError::Parse {
                                    message: "expected identifier segment after `.`".to_string(),
                                    position: next.position,
                                });
                            }
                        }
                    }
                    if self.peek().kind == TokenKind::LParen {
                        return Err(ExprError::Parse {
                            message: "method calls on dotted paths are not supported".to_string(),
                            position: self.peek().position,
                        });
                    }
                    let path_ref = PathRef::from_segments(&segments)?;
                    Ok(Expr::Path(path_ref))
                }
            }
            TokenKind::Eof => Err(ExprError::Parse {
                message: "unexpected end of expression".to_string(),
                position: tok.position,
            }),
            other => Err(ExprError::Parse {
                message: format!("unexpected token `{other:?}`"),
                position: tok.position,
            }),
        }
    }
}
