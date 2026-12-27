use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use serde::Serialize;
use crate::{
    ConstDecl, EnumDecl, EnumVariantDecl, Expr, ExternFnDecl, FnDecl, GenericParam, ImplDecl,
    MatchArm, Pattern, Program, StaticDecl, Stmt, StructDecl, StructFieldDecl, TraitDecl,
    TypeExpr, VariantPayload,
};

#[derive(Debug, Clone, Serialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: &'static str,
    pub stage: &'static str,
    pub message: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokKind {
    // Keywords
    Module, Mod, Use, Include, Pub, Pure, Async, Fn, Extern, Struct, Enum, Trait, Impl,
    Const, Static, Mut, Let, If, Else, While, Loop, For, In, Match, Arena,
    Break, Continue, Return, Unsafe, As, Effects, Pre, Post, True, False, SelfVal,
    // Literals & Ident
    Ident(String),
    Int(i64),
    Int128(i128),
    Float(f64),
    Float32(f32),
    Char(u8),
    Str(String),
    // Delimiters
    LParen, RParen, LBrace, RBrace, LBracket, RBracket,
    // Punctuation & Operators
    Colon, ColonColon, Arrow, FatArrow, Comma, Dot, DotDot, DotDotDot,
    Eq, EqEq, Bang, BangEq, Lt, LtEq, Gt, GtEq,
    AndAnd, OrOr, Amp, Pipe, Caret, Tilde, Shl, Shr,
    Plus, Minus, Star, Slash, Percent, At, Question,
    PlusEq, MinusEq, StarEq, SlashEq, PercentEq, PipeEq, AmpEq, CaretEq, ShlEq, ShrEq,
    Semicolon, Newline, Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokKind,
    pub span: Span,
}

pub struct Lexer<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
    paren_depth: usize,
    bracket_depth: usize,
    pub diags: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str) -> Self {
        let mut pos = 0;
        let bytes = src.as_bytes();
        // Skip optional UTF-8 BOM (common in Windows PowerShell files)
        if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            pos = 3;
        }
        Self {
            bytes,
            pos,
            line: 1,
            col: 1,
            paren_depth: 0,
            bracket_depth: 0,
            diags: Vec::new(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let ch = self.peek()?;
        self.pos += 1;
        if ch == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn span(&self, start: usize, line: usize, col: usize) -> Span {
        Span { start, end: self.pos, line, col }
    }

    fn read_escape(&mut self) -> u8 {
        match self.bump() {
            Some(b'n') => b'\n',
            Some(b'r') => b'\r',
            Some(b't') => b'\t',
            Some(b'0') => 0,
            Some(b'\\') => b'\\',
            Some(b'"') => b'"',
            Some(b'\'') => b'\'',
            Some(b'x') => {
                let h1 = self.bump().and_then(|c| (c as char).to_digit(16)).unwrap_or(0);
                let h2 = self.bump().and_then(|c| (c as char).to_digit(16)).unwrap_or(0);
                ((h1 << 4) | h2) as u8
            }
            Some(c) => c,
            None => 0,
        }
    }

    pub fn tokenize(mut self) -> (Vec<Token>, Vec<Diagnostic>) {
        let mut tokens = Vec::with_capacity(self.bytes.len() / 4);
        while let Some(ch) = self.peek() {
            let (start, line, col) = (self.pos, self.line, self.col);
            match ch {
                b' ' | b'\t' | b'\r' => {
                    self.bump();
                }
                b'\n' => {
                    self.bump();
                    if self.paren_depth == 0 && self.bracket_depth == 0 {
                        tokens.push(Token { kind: TokKind::Newline, span: self.span(start, line, col) });
                    }
                }
                b'/' if self.peek_at(1) == Some(b'/') => {
                    while let Some(c) = self.peek() {
                        if c == b'\n' { break; }
                        self.bump();
                    }
                }
                b'/' if self.peek_at(1) == Some(b'*') => {
                    self.bump();
                    self.bump();
                    let mut depth = 1usize;
                    while depth > 0 {
                        match (self.peek(), self.peek_at(1)) {
                            (Some(b'/'), Some(b'*')) => { self.bump(); self.bump(); depth += 1; }
                            (Some(b'*'), Some(b'/')) => { self.bump(); self.bump(); depth -= 1; }
                            (Some(_), _) => { self.bump(); }
                            (None, _) => {
                                self.diags.push(Diagnostic {
                                    code: "E0102", severity: "error", stage: "lexer",
                                    message: "Unterminated block comment".into(),
                                    span: self.span(start, line, col),
                                });
                                break;
                            }
                        }
                    }
                }
                b'(' => { self.bump(); self.paren_depth += 1; tokens.push(Token { kind: TokKind::LParen, span: self.span(start, line, col) }); }
                b')' => { self.bump(); self.paren_depth = self.paren_depth.saturating_sub(1); tokens.push(Token { kind: TokKind::RParen, span: self.span(start, line, col) }); }
                b'[' => { self.bump(); self.bracket_depth += 1; tokens.push(Token { kind: TokKind::LBracket, span: self.span(start, line, col) }); }
                b']' => { self.bump(); self.bracket_depth = self.bracket_depth.saturating_sub(1); tokens.push(Token { kind: TokKind::RBracket, span: self.span(start, line, col) }); }
                b'{' => { self.bump(); tokens.push(Token { kind: TokKind::LBrace, span: self.span(start, line, col) }); }
                b'}' => { self.bump(); tokens.push(Token { kind: TokKind::RBrace, span: self.span(start, line, col) }); }
                b'"' => {
                    self.bump();
                    let mut raw_bytes = Vec::new();
                    while let Some(c) = self.peek() {
                        if c == b'"' {
                            self.bump();
                            break;
                        }
                        if c == b'\\' {
                            self.bump();
                            raw_bytes.push(self.read_escape());
                        } else {
                            self.bump();
                            raw_bytes.push(c);
                        }
                    }
                    let s = String::from_utf8(raw_bytes)
                        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
                    tokens.push(Token { kind: TokKind::Str(s), span: self.span(start, line, col) });
                }
                b'\'' => {
                    self.bump();
                    let byte = if self.peek() == Some(b'\\') {
                        self.bump();
                        self.read_escape()
                    } else {
                        self.bump().unwrap_or(0)
                    };
                    if self.peek() == Some(b'\'') {
                        self.bump();
                    } else {
                        self.diags.push(Diagnostic {
                            code: "E0103", severity: "error", stage: "lexer",
                            message: "Unterminated character literal".into(),
                            span: self.span(start, line, col),
                        });
                    }
                    tokens.push(Token { kind: TokKind::Char(byte), span: self.span(start, line, col) });
                }
                b':' if self.peek_at(1) == Some(b':') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::ColonColon, span: self.span(start, line, col) }); }
                b':' => { self.bump(); tokens.push(Token { kind: TokKind::Colon, span: self.span(start, line, col) }); }
                b'.' if self.peek_at(1) == Some(b'.') && self.peek_at(2) == Some(b'.') => { self.bump(); self.bump(); self.bump(); tokens.push(Token { kind: TokKind::DotDotDot, span: self.span(start, line, col) }); }
                b'.' if self.peek_at(1) == Some(b'.') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::DotDot, span: self.span(start, line, col) }); }
                b'.' => { self.bump(); tokens.push(Token { kind: TokKind::Dot, span: self.span(start, line, col) }); }
                b'-' if self.peek_at(1) == Some(b'>') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::Arrow, span: self.span(start, line, col) }); }
                b'-' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::MinusEq, span: self.span(start, line, col) }); }
                b'-' => { self.bump(); tokens.push(Token { kind: TokKind::Minus, span: self.span(start, line, col) }); }
                b'+' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::PlusEq, span: self.span(start, line, col) }); }
                b'+' => { self.bump(); tokens.push(Token { kind: TokKind::Plus, span: self.span(start, line, col) }); }
                b'*' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::StarEq, span: self.span(start, line, col) }); }
                b'*' => { self.bump(); tokens.push(Token { kind: TokKind::Star, span: self.span(start, line, col) }); }
                b'/' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::SlashEq, span: self.span(start, line, col) }); }
                b'/' => { self.bump(); tokens.push(Token { kind: TokKind::Slash, span: self.span(start, line, col) }); }
                b'%' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::PercentEq, span: self.span(start, line, col) }); }
                b'%' => { self.bump(); tokens.push(Token { kind: TokKind::Percent, span: self.span(start, line, col) }); }
                b'=' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::EqEq, span: self.span(start, line, col) }); }
                b'=' if self.peek_at(1) == Some(b'>') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::FatArrow, span: self.span(start, line, col) }); }
                b'=' => { self.bump(); tokens.push(Token { kind: TokKind::Eq, span: self.span(start, line, col) }); }
                b'!' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::BangEq, span: self.span(start, line, col) }); }
                b'!' => { self.bump(); tokens.push(Token { kind: TokKind::Bang, span: self.span(start, line, col) }); }
                b'<' if self.peek_at(1) == Some(b'<') && self.peek_at(2) == Some(b'=') => { self.bump(); self.bump(); self.bump(); tokens.push(Token { kind: TokKind::ShlEq, span: self.span(start, line, col) }); }
                b'<' if self.peek_at(1) == Some(b'<') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::Shl, span: self.span(start, line, col) }); }
                b'<' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::LtEq, span: self.span(start, line, col) }); }
                b'<' => { self.bump(); tokens.push(Token { kind: TokKind::Lt, span: self.span(start, line, col) }); }
                b'>' if self.peek_at(1) == Some(b'>') && self.peek_at(2) == Some(b'=') => { self.bump(); self.bump(); self.bump(); tokens.push(Token { kind: TokKind::ShrEq, span: self.span(start, line, col) }); }
                b'>' if self.peek_at(1) == Some(b'>') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::Shr, span: self.span(start, line, col) }); }
                b'>' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::GtEq, span: self.span(start, line, col) }); }
                b'>' => { self.bump(); tokens.push(Token { kind: TokKind::Gt, span: self.span(start, line, col) }); }
                b'&' if self.peek_at(1) == Some(b'&') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::AndAnd, span: self.span(start, line, col) }); }
                b'&' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::AmpEq, span: self.span(start, line, col) }); }
                b'&' => { self.bump(); tokens.push(Token { kind: TokKind::Amp, span: self.span(start, line, col) }); }
                b'|' if self.peek_at(1) == Some(b'|') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::OrOr, span: self.span(start, line, col) }); }
                b'|' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::PipeEq, span: self.span(start, line, col) }); }
                b'|' => { self.bump(); tokens.push(Token { kind: TokKind::Pipe, span: self.span(start, line, col) }); }
                b'^' if self.peek_at(1) == Some(b'=') => { self.bump(); self.bump(); tokens.push(Token { kind: TokKind::CaretEq, span: self.span(start, line, col) }); }
                b'^' => { self.bump(); tokens.push(Token { kind: TokKind::Caret, span: self.span(start, line, col) }); }
                b'~' => { self.bump(); tokens.push(Token { kind: TokKind::Tilde, span: self.span(start, line, col) }); }
                b'@' => { self.bump(); tokens.push(Token { kind: TokKind::At, span: self.span(start, line, col) }); }
                b',' => { self.bump(); tokens.push(Token { kind: TokKind::Comma, span: self.span(start, line, col) }); }
                b'?' => { self.bump(); tokens.push(Token { kind: TokKind::Question, span: self.span(start, line, col) }); }
                b';' => {
                    self.bump();
                    self.diags.push(Diagnostic {
                        code: "W0101",
                        severity: "warning",
                        stage: "lexer",
                        message: "Semicolons are not used in FEF9.".into(),
                        span: self.span(start, line, col),
                    });
                    tokens.push(Token { kind: TokKind::Semicolon, span: self.span(start, line, col) });
                }
                b'0'..=b'9' => {
                    if ch == b'0' && matches!(self.peek_at(1), Some(b'x' | b'X')) {
                        self.bump();
                        self.bump();
                        let dig_start = self.pos;
                        while let Some(c) = self.peek() {
                            if c.is_ascii_hexdigit() || c == b'_' { self.bump(); } else { break; }
                        }
                        let raw = std::str::from_utf8(&self.bytes[dig_start..self.pos]).unwrap_or("0").replace('_', "");
                        if self.bytes[self.pos..].starts_with(b"i128") || self.bytes[self.pos..].starts_with(b"u128") {
                            let is_u = self.bytes[self.pos] == b'u';
                            for _ in 0..4 { self.bump(); }
                            let val = if is_u {
                                u128::from_str_radix(&raw, 16).unwrap_or(0) as i128
                            } else {
                                i128::from_str_radix(&raw, 16).unwrap_or(0)
                            };
                            tokens.push(Token { kind: TokKind::Int128(val), span: self.span(start, line, col) });
                        } else if let Ok(u) = u64::from_str_radix(&raw, 16) {
                            tokens.push(Token { kind: TokKind::Int(u as i64), span: self.span(start, line, col) });
                        } else {
                            let val = u128::from_str_radix(&raw, 16).unwrap_or(0) as i128;
                            tokens.push(Token { kind: TokKind::Int128(val), span: self.span(start, line, col) });
                        }
                    } else if ch == b'0' && matches!(self.peek_at(1), Some(b'b' | b'B')) {
                        self.bump();
                        self.bump();
                        let dig_start = self.pos;
                        while let Some(c) = self.peek() {
                            if c == b'0' || c == b'1' || c == b'_' { self.bump(); } else { break; }
                        }
                        let raw = std::str::from_utf8(&self.bytes[dig_start..self.pos]).unwrap_or("0").replace('_', "");
                        if self.bytes[self.pos..].starts_with(b"i128") || self.bytes[self.pos..].starts_with(b"u128") {
                            let is_u = self.bytes[self.pos] == b'u';
                            for _ in 0..4 { self.bump(); }
                            let val = if is_u {
                                u128::from_str_radix(&raw, 2).unwrap_or(0) as i128
                            } else {
                                i128::from_str_radix(&raw, 2).unwrap_or(0)
                            };
                            tokens.push(Token { kind: TokKind::Int128(val), span: self.span(start, line, col) });
                        } else if let Ok(u) = u64::from_str_radix(&raw, 2) {
                            tokens.push(Token { kind: TokKind::Int(u as i64), span: self.span(start, line, col) });
                        } else {
                            let val = u128::from_str_radix(&raw, 2).unwrap_or(0) as i128;
                            tokens.push(Token { kind: TokKind::Int128(val), span: self.span(start, line, col) });
                        }
                    } else {
                        while let Some(c) = self.peek() {
                            if c.is_ascii_digit() || c == b'_' { self.bump(); } else { break; }
                        }
                        let is_exp = matches!(self.peek(), Some(b'e' | b'E'))
                            && (self.peek_at(1).map(|c| c.is_ascii_digit()).unwrap_or(false)
                                || (matches!(self.peek_at(1), Some(b'+' | b'-'))
                                    && self.peek_at(2).map(|c| c.is_ascii_digit()).unwrap_or(false)));
                        let has_f_suffix = self.bytes[self.pos..].starts_with(b"f32") || self.bytes[self.pos..].starts_with(b"f64");
                        if (self.peek() == Some(b'.') && self.peek_at(1).map(|c| c.is_ascii_digit()).unwrap_or(false)) || is_exp || has_f_suffix {
                            if self.peek() == Some(b'.') {
                                self.bump();
                                while let Some(c) = self.peek() {
                                    if c.is_ascii_digit() || c == b'_' { self.bump(); } else { break; }
                                }
                            }
                            if matches!(self.peek(), Some(b'e' | b'E')) {
                                self.bump();
                                if matches!(self.peek(), Some(b'+' | b'-')) {
                                    self.bump();
                                }
                                while let Some(c) = self.peek() {
                                    if c.is_ascii_digit() || c == b'_' { self.bump(); } else { break; }
                                }
                            }
                            let num_end = self.pos;
                            let raw = std::str::from_utf8(&self.bytes[start..num_end]).unwrap_or("0").replace('_', "");
                            if self.bytes[self.pos..].starts_with(b"f32") {
                                for _ in 0..3 { self.bump(); }
                                let val = raw.parse::<f32>().unwrap_or(0.0);
                                tokens.push(Token { kind: TokKind::Float32(val), span: self.span(start, line, col) });
                            } else {
                                if self.bytes[self.pos..].starts_with(b"f64") {
                                    for _ in 0..3 { self.bump(); }
                                }
                                let val = raw.parse::<f64>().unwrap_or(0.0);
                                tokens.push(Token { kind: TokKind::Float(val), span: self.span(start, line, col) });
                            }
                        } else {
                            let num_end = self.pos;
                            let raw = std::str::from_utf8(&self.bytes[start..num_end]).unwrap_or("0").replace('_', "");
                            if self.bytes[num_end..].starts_with(b"i128") || self.bytes[num_end..].starts_with(b"u128") {
                                let is_u = self.bytes[num_end] == b'u';
                                for _ in 0..4 { self.bump(); }
                                let val = if is_u {
                                    raw.parse::<u128>().unwrap_or(0) as i128
                                } else {
                                    raw.parse::<i128>().unwrap_or(0)
                                };
                                tokens.push(Token { kind: TokKind::Int128(val), span: self.span(start, line, col) });
                            } else if let Some(mult) = if self.bytes[num_end..].starts_with(b"kb") {
                                Some(1024i64)
                            } else if self.bytes[num_end..].starts_with(b"mb") {
                                Some(1024i64 * 1024)
                            } else if self.bytes[num_end..].starts_with(b"gb") {
                                Some(1024i64 * 1024 * 1024)
                            } else {
                                None
                            } {
                                self.bump(); self.bump();
                                let val = raw.parse::<u64>().map(|u| u as i64).unwrap_or_else(|_| raw.parse::<i64>().unwrap_or(0));
                                tokens.push(Token { kind: TokKind::Int(val.saturating_mul(mult)), span: self.span(start, line, col) });
                            } else if let Ok(u) = raw.parse::<u64>() {
                                tokens.push(Token { kind: TokKind::Int(u as i64), span: self.span(start, line, col) });
                            } else if let Ok(u) = raw.parse::<u128>() {
                                tokens.push(Token { kind: TokKind::Int128(u as i128), span: self.span(start, line, col) });
                            } else {
                                let val = raw.parse::<i64>().unwrap_or(0);
                                tokens.push(Token { kind: TokKind::Int(val), span: self.span(start, line, col) });
                            }
                        }
                    }
                }
                c if c.is_ascii_alphabetic() || c == b'_' => {
                    while let Some(c2) = self.peek() {
                        if c2.is_ascii_alphanumeric() || c2 == b'_' { self.bump(); } else { break; }
                    }
                    let word = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("");
                    let kind = match word {
                        "module" => TokKind::Module,
                        "mod" => TokKind::Mod,
                        "use" => TokKind::Use,
                        "include" => TokKind::Include,
                        "pub" => TokKind::Pub,
                        "pure" => TokKind::Pure,
                        "async" => TokKind::Async,
                        "fn" => TokKind::Fn,
                        "extern" => TokKind::Extern,
                        "struct" => TokKind::Struct,
                        "enum" => TokKind::Enum,
                        "trait" => TokKind::Trait,
                        "impl" => TokKind::Impl,
                        "const" => TokKind::Const,
                        "static" => TokKind::Static,
                        "mut" => TokKind::Mut,
                        "let" => TokKind::Let,
                        "if" => TokKind::If,
                        "else" => TokKind::Else,
                        "while" => TokKind::While,
                        "loop" => TokKind::Loop,
                        "for" => TokKind::For,
                        "in" => TokKind::In,
                        "match" => TokKind::Match,
                        "arena" => TokKind::Arena,
                        "break" => TokKind::Break,
                        "continue" => TokKind::Continue,
                        "return" => TokKind::Return,
                        "unsafe" => TokKind::Unsafe,
                        "as" => TokKind::As,
                        "effects" => TokKind::Effects,
                        "pre" => TokKind::Pre,
                        "post" => TokKind::Post,
                        "true" => TokKind::True,
                        "false" => TokKind::False,
                        "self" => TokKind::SelfVal,
                        other => TokKind::Ident(other.to_string()),
                    };
                    tokens.push(Token { kind, span: self.span(start, line, col) });
                }
                other => {
                    self.bump();
                    self.diags.push(Diagnostic {
                        code: "E0101",
                        severity: "error",
                        stage: "lexer",
                        message: format!("Unexpected character `{}`", other as char),
                        span: self.span(start, line, col),
                    });
                }
            }
        }
        tokens.push(Token { kind: TokKind::Eof, span: self.span(self.pos, self.line, self.col) });
        (tokens, self.diags)
    }
}

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    pending_gt: usize,
    allow_struct_lit: bool,
    pub includes: Vec<String>,
    pub diags: Vec<Diagnostic>,
    known_structs: HashSet<String>,
    known_enums: HashSet<String>,
    tagged_enums: HashSet<String>,
}

impl Parser {
    pub fn new(tokens: Vec<Token>, diags: Vec<Diagnostic>) -> Self {
        let mut known_enums = HashSet::new();
        known_enums.insert("Option".into());
        known_enums.insert("Result".into());
        let mut tagged_enums = HashSet::new();
        tagged_enums.insert("Option".into());
        tagged_enums.insert("Result".into());
        Self {
            tokens,
            pos: 0,
            pending_gt: 0,
            allow_struct_lit: true,
            includes: Vec::new(),
            diags,
            known_structs: HashSet::new(),
            known_enums,
            tagged_enums,
        }
    }

    fn at_gt(&self) -> bool {
        self.pending_gt > 0 || matches!(self.current().kind, TokKind::Gt | TokKind::Shr)
    }

    fn consume_gt(&mut self) -> bool {
        if self.pending_gt > 0 {
            self.pending_gt -= 1;
            return true;
        }
        match self.current().kind {
            TokKind::Gt => {
                self.bump();
                true
            }
            TokKind::Shr => {
                self.bump();
                self.pending_gt += 1;
                true
            }
            _ => false,
        }
    }

    fn current(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        &self.tokens[(self.pos + offset).min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.current().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        t
    }

    fn skip_sep(&mut self) {
        while matches!(self.current().kind, TokKind::Newline | TokKind::Semicolon) {
            self.bump();
        }
    }

    fn skip_newlines(&mut self) {
        while self.current().kind == TokKind::Newline {
            self.bump();
        }
    }

    fn err(&mut self, code: &'static str, message: impl Into<String>) {
        self.diags.push(Diagnostic {
            code,
            severity: "error",
            stage: "parser",
            message: message.into(),
            span: self.current().span.clone(),
        });
    }

    fn skip_balanced_braces(&mut self) {
        if self.current().kind != TokKind::LBrace { return; }
        self.bump();
        let mut depth = 1usize;
        while depth > 0 && self.current().kind != TokKind::Eof {
            match self.bump().kind {
                TokKind::LBrace => depth += 1,
                TokKind::RBrace => depth -= 1,
                _ => {}
            }
        }
    }

    fn skip_balanced_parens(&mut self) {
        if self.current().kind != TokKind::LParen { return; }
        self.bump();
        let mut depth = 1usize;
        while depth > 0 && self.current().kind != TokKind::Eof {
            match self.bump().kind {
                TokKind::LParen => depth += 1,
                TokKind::RParen => depth -= 1,
                _ => {}
            }
        }
    }

    fn synchronize_top_level(&mut self) {
        let start_pos = self.pos;
        while !matches!(
            self.current().kind,
            TokKind::Pub
                | TokKind::Pure
                | TokKind::Async
                | TokKind::Fn
                | TokKind::Extern
                | TokKind::Struct
                | TokKind::Enum
                | TokKind::Trait
                | TokKind::Impl
                | TokKind::Const
                | TokKind::Static
                | TokKind::Module
                | TokKind::Mod
                | TokKind::Use
                | TokKind::Include
                | TokKind::At
                | TokKind::Eof
        ) {
            self.bump();
        }
        if self.pos == start_pos && self.current().kind != TokKind::Eof {
            self.bump();
        }
    }

    fn synchronize_stmt(&mut self) {
        let start_pos = self.pos;
        while !matches!(
            self.current().kind,
            TokKind::Newline | TokKind::Semicolon | TokKind::RBrace | TokKind::Eof
        ) {
            self.bump();
        }
        if self.pos == start_pos
            && !matches!(self.current().kind, TokKind::RBrace | TokKind::Eof)
        {
            self.bump();
        }
    }

    pub fn parse_program(&mut self) -> (Program, Vec<Diagnostic>) {
        let mut prog = Program::default();
        self.skip_sep();

        while self.current().kind != TokKind::Eof {
            let mut is_no_mangle = false;
            let mut is_export_c = false;
            let mut is_test = false;
            let mut is_packed = false;
            let mut is_repr_c = false;
            let mut is_json = false;
            while self.current().kind == TokKind::At {
                self.bump();
                if let TokKind::Ident(attr) = self.bump().kind {
                    match attr.as_str() {
                        "no_mangle" => is_no_mangle = true,
                        "test" => is_test = true,
                        "packed" => is_packed = true,
                        "json" => is_json = true,
                        "repr" => {
                            if self.current().kind == TokKind::LParen {
                                self.bump();
                                if let TokKind::Ident(r) = self.current().kind.clone() {
                                    if r == "C" { is_repr_c = true; }
                                    if r == "packed" { is_packed = true; }
                                    self.bump();
                                }
                                if self.current().kind == TokKind::RParen { self.bump(); }
                            }
                        }
                        "export" => {
                            is_export_c = true;
                            if self.current().kind == TokKind::LParen {
                                self.skip_balanced_parens();
                            }
                        }
                        _ => {
                            if self.current().kind == TokKind::LParen {
                                self.skip_balanced_parens();
                            }
                        }
                    }
                }
                self.skip_sep();
            }

            match self.current().kind.clone() {
                TokKind::Module => {
                    self.bump();
                    loop {
                        let seg = match self.current().kind.clone() {
                            TokKind::Ident(s) => s,
                            TokKind::Arena => "arena".to_string(),
                            _ => break,
                        };
                        prog.module_path.push(seg);
                        self.bump();
                        if self.current().kind == TokKind::ColonColon { self.bump(); } else { break; }
                    }
                }
                TokKind::Mod => {
                    self.bump();
                    if let TokKind::Ident(mname) = self.bump().kind {
                        prog.submodules.push(mname);
                    } else {
                        self.err("E0232", "Expected module name after `mod`");
                    }
                }
                TokKind::Use => {
                    self.bump();
                    let mut path = String::new();
                    loop {
                        let seg = match self.current().kind.clone() {
                            TokKind::Ident(s) => s,
                            TokKind::Arena => "arena".to_string(),
                            _ => break,
                        };
                        if !path.is_empty() { path.push_str("::"); }
                        path.push_str(&seg);
                        self.bump();
                        if self.current().kind == TokKind::ColonColon {
                            self.bump();
                            if self.current().kind == TokKind::LBrace {
                                self.skip_balanced_braces();
                                break;
                            }
                            if self.current().kind == TokKind::Star {
                                path.push_str("::*");
                                self.bump();
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    if !path.is_empty() {
                        prog.imports.push(path);
                    }
                }
                TokKind::Include => {
                    self.bump();
                    if let TokKind::Str(p) = self.bump().kind {
                        self.includes.push(p);
                    } else {
                        self.err("E0210", "Expected string path after `include`");
                    }
                }
                TokKind::Impl => {
                    if let Some(imp) = self.parse_impl() {
                        prog.impls.push(imp);
                    }
                }
                TokKind::Pub | TokKind::Pure | TokKind::Async | TokKind::Fn | TokKind::Extern
                | TokKind::Struct | TokKind::Enum | TokKind::Trait | TokKind::Const | TokKind::Static => {
                    let mut is_pub = false;
                    if self.current().kind == TokKind::Pub {
                        self.bump();
                        is_pub = true;
                    }
                    match self.current().kind.clone() {
                        TokKind::Mod => {
                            self.bump();
                            if let TokKind::Ident(mname) = self.bump().kind {
                                prog.submodules.push(mname);
                            } else {
                                self.err("E0232", "Expected module name after `pub mod`");
                            }
                        }
                        TokKind::Struct => {
                            if let Some(s) = self.parse_struct(is_pub, is_packed, is_repr_c, is_json) {
                                self.known_structs.insert(s.name.clone());
                                prog.structs.push(s);
                            }
                        }
                        TokKind::Enum => {
                            if let Some(e) = self.parse_enum(is_pub) {
                                self.known_enums.insert(e.name.clone());
                                if e.is_tagged_union() {
                                    self.tagged_enums.insert(e.name.clone());
                                }
                                prog.enums.push(e);
                            }
                        }
                        TokKind::Trait => {
                            if let Some(tr) = self.parse_trait(is_pub) {
                                prog.traits.push(tr);
                            }
                        }
                        TokKind::Const => {
                            if let Some(c) = self.parse_const(is_pub) {
                                prog.consts.push(c);
                            }
                        }
                        TokKind::Static => {
                            if let Some(s) = self.parse_static(is_pub) {
                                prog.statics.push(s);
                            }
                        }
                        TokKind::Extern => {
                            if let Some(ef) = self.parse_extern_fn() {
                                prog.extern_fns.push(ef);
                            }
                        }
                        TokKind::Pure | TokKind::Async | TokKind::Fn => {
                            if let Some(f) = self.parse_fn(is_pub, is_no_mangle, is_export_c, is_test, None) {
                                prog.functions.push(f);
                            }
                        }
                        _ => {
                            self.err("E0201", "Expected item declaration after `pub`");
                            self.bump();
                        }
                    }
                }
                TokKind::Eof => break,
                _ => {
                    self.err("E0201", format!("Unexpected top-level token {:?}", self.current().kind));
                    self.synchronize_top_level();
                }
            }
            self.skip_sep();
        }
        (prog, std::mem::take(&mut self.diags))
    }

    fn parse_generic_params(&mut self) -> Vec<GenericParam> {
        let mut out = Vec::new();
        if self.current().kind != TokKind::Lt {
            return out;
        }
        self.bump();
        while !self.at_gt() && self.current().kind != TokKind::Eof {
            let before = self.pos;
            if matches!(&self.current().kind, TokKind::Const) {
                self.bump();
                let TokKind::Ident(name) = self.bump().kind else {
                    self.err("E0229", "Expected const generic parameter name");
                    break;
                };
                let ty = if self.current().kind == TokKind::Colon {
                    self.bump();
                    self.parse_type()
                } else {
                    TypeExpr::Usize
                };
                out.push(GenericParam::Const { name, ty });
            } else if let TokKind::Ident(name) = self.current().kind.clone() {
                self.bump();
                let mut bounds = Vec::new();
                if self.current().kind == TokKind::Colon {
                    self.bump();
                    while let TokKind::Ident(b) = self.current().kind.clone() {
                        bounds.push(b);
                        self.bump();
                        if self.current().kind == TokKind::Plus {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                }
                out.push(GenericParam::Type { name, bounds });
            } else {
                self.err("E0229", format!("Expected generic parameter, found {:?}", self.current().kind));
                break;
            }
            if self.current().kind == TokKind::Comma {
                self.bump();
            } else if !self.at_gt() {
                break;
            }
            if self.pos == before && !self.at_gt() && self.current().kind != TokKind::Eof {
                self.bump();
            }
        }
        if !self.consume_gt() {
            self.err("E0204", "Expected `>` closing generic parameters");
        }
        out
    }

    fn parse_type_arg_list(&mut self) -> Vec<TypeExpr> {
        let mut args = Vec::new();
        if self.current().kind != TokKind::Lt {
            return args;
        }
        self.bump();
        while !self.at_gt() && self.current().kind != TokKind::Eof {
            let before = self.pos;
            if let TokKind::Int(n) = self.current().kind {
                self.bump();
                args.push(TypeExpr::ConstInt(n.max(0) as usize));
            } else {
                args.push(self.parse_type());
            }
            if self.current().kind == TokKind::Comma {
                self.bump();
            } else {
                break;
            }
            if self.pos == before && !self.at_gt() && self.current().kind != TokKind::Eof {
                self.bump();
            }
        }
        let _ = self.consume_gt();
        args
    }

    fn parse_trait(&mut self, is_pub: bool) -> Option<TraitDecl> {
        self.bump(); // trait
        let TokKind::Ident(name) = self.bump().kind else {
            self.err("E0230", "Expected trait name");
            return None;
        };
        let generics = self.parse_generic_params();
        self.skip_sep();
        if self.current().kind != TokKind::LBrace {
            self.err("E0203", "Expected `{` in trait declaration");
            return None;
        }
        self.bump();
        self.skip_sep();
        let mut methods = Vec::new();
        while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
            let before = self.pos;
            let mut m_pub = false;
            if self.current().kind == TokKind::Pub {
                self.bump();
                m_pub = true;
            }
            if matches!(self.current().kind, TokKind::Pure | TokKind::Async | TokKind::Fn) {
                let mut is_pure = false;
                let mut is_async = false;
                loop {
                    match self.current().kind {
                        TokKind::Pure => { self.bump(); is_pure = true; }
                        TokKind::Async => { self.bump(); is_async = true; }
                        _ => break,
                    }
                }
                if self.current().kind == TokKind::Fn {
                    self.bump();
                    if let TokKind::Ident(mname) = self.bump().kind {
                        let mgenerics = self.parse_generic_params();
                        let (params, _) = self.parse_params(Some("Self"));
                        let ret_type = if self.current().kind == TokKind::Arrow {
                            self.bump();
                            self.parse_type()
                        } else {
                            TypeExpr::Void
                        };
                        let mut effects = Vec::new();
                        self.skip_sep();
                        if self.current().kind == TokKind::Effects {
                            self.bump();
                            if self.current().kind == TokKind::LBracket {
                                self.bump();
                                while self.current().kind != TokKind::RBracket && self.current().kind != TokKind::Eof {
                                    if let TokKind::Ident(eff) = self.bump().kind { effects.push(eff); }
                                    if self.current().kind == TokKind::Comma { self.bump(); }
                                }
                                if self.current().kind == TokKind::RBracket { self.bump(); }
                            }
                            self.skip_sep();
                        }
                        let stmts = if self.current().kind == TokKind::LBrace {
                            self.parse_block()
                        } else {
                            Vec::new()
                        };
                        methods.push(FnDecl {
                            is_pub: m_pub,
                            is_pure,
                            is_async,
                            is_no_mangle: false,
                            is_export_c: false,
                            is_test: false,
                            name: mname,
                            generics: mgenerics,
                            params,
                            ret_type,
                            effects,
                            pre_conds: Vec::new(),
                            post_conds: Vec::new(),
                            stmts,
                        });
                    }
                }
            } else {
                self.err("E0231", format!("Expected method inside `trait {}`", name));
                self.bump();
            }
            if self.pos == before && self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                self.bump();
            }
            self.skip_sep();
        }
        if self.current().kind == TokKind::RBrace { self.bump(); } else { self.err("E0204", "Unclosed `{` in trait"); }
        Some(TraitDecl { is_pub, name, generics, methods })
    }

    fn parse_impl(&mut self) -> Option<ImplDecl> {
        self.bump(); // impl
        let generics = self.parse_generic_params();
        let TokKind::Ident(first_name) = self.bump().kind else {
            self.err("E0226", "Expected type name after `impl`");
            return None;
        };
        let first_args = self.parse_type_arg_list();
        let (trait_name, target, target_args) = if self.current().kind == TokKind::For {
            self.bump(); // for
            let TokKind::Ident(tname) = self.bump().kind else {
                self.err("E0226", "Expected target type after `for` in trait impl");
                return None;
            };
            let targs = self.parse_type_arg_list();
            (Some(first_name), tname, targs)
        } else {
            (None, first_name, first_args)
        };
        if !self.known_enums.contains(&target) {
            self.known_structs.insert(target.clone());
        }
        self.skip_sep();
        if self.current().kind != TokKind::LBrace {
            self.err("E0203", "Expected `{` in impl block");
            return None;
        }
        self.bump();
        self.skip_sep();
        let mut methods = Vec::new();
        while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
            let mut is_pub = false;
            if self.current().kind == TokKind::Pub {
                self.bump();
                is_pub = true;
            }
            if matches!(self.current().kind, TokKind::Pure | TokKind::Async | TokKind::Fn) {
                if let Some(mut m) = self.parse_fn(is_pub, false, false, false, Some(&target)) {
                    m.name = format!("{}__{}", target, m.name);
                    methods.push(m);
                }
            } else {
                self.err("E0227", format!("Expected method inside `impl {}`", target));
                self.bump();
            }
            self.skip_sep();
        }
        if self.current().kind == TokKind::RBrace { self.bump(); } else { self.err("E0204", "Unclosed `{` in impl block"); }
        Some(ImplDecl { generics, trait_name, target, target_args, methods })
    }

    fn parse_type(&mut self) -> TypeExpr {
        let base = match self.current().kind.clone() {
            TokKind::Amp => {
                self.bump();
                let is_mut = if self.current().kind == TokKind::Mut {
                    self.bump();
                    true
                } else {
                    false
                };
                if self.current().kind == TokKind::LBracket {
                    self.bump();
                    let elem = self.parse_type();
                    if self.current().kind == TokKind::RBracket {
                        self.bump();
                    } else {
                        self.err("E0204", "Expected `]` in slice type");
                    }
                    TypeExpr::Slice { elem: Box::new(elem), is_mut }
                } else if !is_mut && matches!(&self.current().kind, TokKind::Ident(s) if s == "str") {
                    self.bump();
                    TypeExpr::StrSlice
                } else {
                    let inner = self.parse_type();
                    TypeExpr::Ptr(Box::new(inner))
                }
            }
            TokKind::Star => {
                self.bump();
                if self.current().kind == TokKind::Mut { self.bump(); }
                else if matches!(&self.current().kind, TokKind::Ident(s) if s == "const") { self.bump(); }
                let inner = self.parse_type();
                TypeExpr::Ptr(Box::new(inner))
            }
            TokKind::LParen => {
                self.bump();
                if self.current().kind == TokKind::RParen {
                    self.bump();
                    return TypeExpr::Void;
                }
                let inner = self.parse_type();
                if self.current().kind == TokKind::RParen { self.bump(); }
                inner
            }
            TokKind::LBracket => {
                // [T; N] syntax
                self.bump();
                let elem = self.parse_type();
                if matches!(self.current().kind, TokKind::Semicolon | TokKind::Comma) {
                    self.bump();
                }
                let (len, len_const) = match self.bump().kind {
                    TokKind::Int(n) if n >= 0 => (n as usize, None),
                    TokKind::Ident(c) => (0, Some(c)),
                    _ => (0, None),
                };
                if self.current().kind == TokKind::RBracket { self.bump(); }
                TypeExpr::Array { elem: Box::new(elem), len, len_const }
            }
            TokKind::Fn => {
                self.bump();
                let mut params = Vec::new();
                if self.current().kind == TokKind::LParen {
                    self.bump();
                    while self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
                        let before = self.pos;
                        params.push(self.parse_type());
                        if self.current().kind == TokKind::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                        if self.pos == before && self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
                            self.bump();
                        }
                    }
                    if self.current().kind == TokKind::RParen { self.bump(); }
                }
                let ret = if self.current().kind == TokKind::Arrow {
                    self.bump();
                    self.parse_type()
                } else {
                    TypeExpr::Void
                };
                TypeExpr::FnPtr { params, ret: Box::new(ret) }
            }
            TokKind::Ident(name) => {
                self.bump();
                let ty = match name.as_str() {
                    "i8" => TypeExpr::I8,
                    "i16" => TypeExpr::I16,
                    "i32" => TypeExpr::I32,
                    "i64" => TypeExpr::I64,
                    "u8" => TypeExpr::U8,
                    "u16" => TypeExpr::U16,
                    "u32" => TypeExpr::U32,
                    "u64" => TypeExpr::U64,
                    "usize" => TypeExpr::Usize,
                    "isize" => TypeExpr::Isize,
                    "i128" => TypeExpr::I128,
                    "u128" => TypeExpr::U128,
                    "f32" => TypeExpr::F32,
                    "f64" => TypeExpr::F64,
                    "bool" => TypeExpr::Bool,
                    "void" => TypeExpr::Void,
                    "ptr" | "str" => TypeExpr::Ptr(Box::new(TypeExpr::U8)),
                    "String" => TypeExpr::Named("String".into()),
                    other => {
                        if let Some(rest) = other.strip_prefix('u') {
                            if let Ok(bits) = rest.parse::<u16>() {
                                if (1..=127).contains(&bits) {
                                    TypeExpr::BitInt { bits, signed: false }
                                } else {
                                    TypeExpr::Named(other.to_string())
                                }
                            } else {
                                TypeExpr::Named(other.to_string())
                            }
                        } else if let Some(rest) = other.strip_prefix('i') {
                            if let Ok(bits) = rest.parse::<u16>() {
                                if (1..=127).contains(&bits) {
                                    TypeExpr::BitInt { bits, signed: true }
                                } else {
                                    TypeExpr::Named(other.to_string())
                                }
                            } else {
                                TypeExpr::Named(other.to_string())
                            }
                        } else {
                            TypeExpr::Named(other.to_string())
                        }
                    }
                };
                if self.current().kind == TokKind::Lt {
                    let args = self.parse_type_arg_list();
                    TypeExpr::Generic { name, args }
                } else if self.current().kind == TokKind::LBracket {
                    self.bump();
                    let (d1, c1) = match self.bump().kind {
                        TokKind::Int(n) if n >= 0 => (n as usize, None),
                        TokKind::Ident(c) => (0, Some(c)),
                        _ => (0, None),
                    };
                    if self.current().kind == TokKind::Comma {
                        self.bump();
                        let (d2, c2) = match self.bump().kind {
                            TokKind::Int(n) if n >= 0 => (n as usize, None),
                            TokKind::Ident(c) => (0, Some(c)),
                            _ => (0, None),
                        };
                        if self.current().kind == TokKind::RBracket { self.bump(); }
                        let mut col_major = true;
                        if self.current().kind == TokKind::At {
                            self.bump();
                            if let TokKind::Ident(a) = self.bump().kind {
                                if a == "layout" && self.current().kind == TokKind::LParen {
                                    self.bump();
                                    while self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
                                        if let TokKind::Ident(opt) = self.bump().kind {
                                            if opt == "row_major" { col_major = false; }
                                            if opt == "col_major" { col_major = true; }
                                        }
                                        if self.current().kind == TokKind::LParen { self.skip_balanced_parens(); }
                                        if self.current().kind == TokKind::Comma { self.bump(); }
                                    }
                                    if self.current().kind == TokKind::RParen { self.bump(); }
                                }
                            }
                        }
                        TypeExpr::Matrix { elem: Box::new(ty), rows: d1, cols: d2, rows_const: c1, cols_const: c2, col_major }
                    } else {
                        if self.current().kind == TokKind::RBracket { self.bump(); }
                        TypeExpr::Array { elem: Box::new(ty), len: d1, len_const: c1 }
                    }
                } else {
                    ty
                }
            }
            _ => {
                self.err("E0211", format!("Expected type, found {:?}", self.current().kind));
                if !matches!(
                    self.current().kind,
                    TokKind::RBrace | TokKind::RParen | TokKind::RBracket | TokKind::Comma | TokKind::Newline | TokKind::Eof
                ) {
                    self.bump();
                }
                TypeExpr::I64
            }
        };
        // Skip optional trailing @layout(...) on pointer-to-matrix params
        if self.current().kind == TokKind::At {
            self.bump();
            if let TokKind::Ident(_) = self.bump().kind {
                if self.current().kind == TokKind::LParen {
                    self.skip_balanced_parens();
                }
            }
        }
        base
    }

    fn parse_struct(&mut self, is_pub: bool, is_packed: bool, is_repr_c: bool, is_json: bool) -> Option<StructDecl> {
        self.bump(); // struct
        let name = match self.bump().kind {
            TokKind::Ident(n) => n,
            _ => { self.err("E0212", "Expected struct name"); return None; }
        };
        let generics = self.parse_generic_params();
        self.skip_sep();
        if self.current().kind != TokKind::LBrace {
            self.err("E0203", "Expected `{` in struct declaration");
            return None;
        }
        self.bump();
        self.skip_sep();
        let mut fields = Vec::new();
        while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
            let mut f_pub = false;
            if self.current().kind == TokKind::Pub { self.bump(); f_pub = true; }
            let TokKind::Ident(fname) = self.bump().kind else {
                self.err("E0213", "Expected field name");
                break;
            };
            if self.current().kind == TokKind::Colon { self.bump(); }
            let fty = self.parse_type();
            fields.push(StructFieldDecl { is_pub: f_pub, name: fname, ty: fty });
            if self.current().kind == TokKind::Comma { self.bump(); }
            self.skip_sep();
        }
        if self.current().kind == TokKind::RBrace { self.bump(); } else { self.err("E0204", "Unclosed `{` in struct"); }
        Some(StructDecl { is_pub, is_packed, is_repr_c, is_json, name, generics, fields })
    }

    fn parse_enum(&mut self, is_pub: bool) -> Option<EnumDecl> {
        self.bump(); // enum
        let name = match self.bump().kind {
            TokKind::Ident(n) => n,
            _ => { self.err("E0214", "Expected enum name"); return None; }
        };
        let generics = self.parse_generic_params();
        self.skip_sep();
        if self.current().kind != TokKind::LBrace {
            self.err("E0203", "Expected `{` in enum declaration");
            return None;
        }
        self.bump();
        self.skip_sep();
        let mut variants = Vec::new();
        while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
            let before = self.pos;
            let TokKind::Ident(vname) = self.bump().kind else {
                self.err("E0215", "Expected enum variant name");
                break;
            };
            let payload = if self.current().kind == TokKind::LParen {
                self.bump();
                let mut tys = Vec::new();
                while self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
                    tys.push(self.parse_type());
                    if self.current().kind == TokKind::Comma {
                        self.bump();
                    } else {
                        break;
                    }
                }
                if self.current().kind == TokKind::RParen { self.bump(); }
                VariantPayload::Tuple(tys)
            } else if self.current().kind == TokKind::LBrace {
                self.bump();
                self.skip_sep();
                let mut fields = Vec::new();
                while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                    let TokKind::Ident(fname) = self.bump().kind else {
                        self.err("E0213", "Expected field name in enum variant");
                        break;
                    };
                    if self.current().kind == TokKind::Colon { self.bump(); }
                    let fty = self.parse_type();
                    fields.push(StructFieldDecl { is_pub: true, name: fname, ty: fty });
                    if self.current().kind == TokKind::Comma { self.bump(); }
                    self.skip_sep();
                }
                if self.current().kind == TokKind::RBrace { self.bump(); }
                VariantPayload::Struct(fields)
            } else {
                VariantPayload::Unit
            };
            let value = if self.current().kind == TokKind::Eq {
                self.bump();
                let neg = if self.current().kind == TokKind::Minus { self.bump(); true } else { false };
                if let TokKind::Int(n) = self.bump().kind {
                    Some(if neg { -n } else { n })
                } else {
                    None
                }
            } else {
                None
            };
            variants.push(EnumVariantDecl { name: vname, payload, value });
            if self.current().kind == TokKind::Comma { self.bump(); }
            if self.pos == before && self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                self.bump();
            }
            self.skip_sep();
        }
        if self.current().kind == TokKind::RBrace { self.bump(); } else { self.err("E0204", "Unclosed `{` in enum"); }
        Some(EnumDecl { is_pub, name, generics, variants })
    }

    fn parse_const(&mut self, is_pub: bool) -> Option<ConstDecl> {
        self.bump(); // const
        let TokKind::Ident(name) = self.bump().kind else {
            self.err("E0216", "Expected constant name");
            return None;
        };
        let ty = if self.current().kind == TokKind::Colon {
            self.bump();
            self.parse_type()
        } else {
            TypeExpr::I64
        };
        if self.current().kind != TokKind::Eq {
            self.err("E0206", "Expected `=` in const declaration");
            return None;
        }
        self.bump();
        let value = self.parse_expr()?;
        Some(ConstDecl { is_pub, name, ty, value })
    }

    fn parse_static(&mut self, is_pub: bool) -> Option<StaticDecl> {
        self.bump(); // static
        let is_mut = if self.current().kind == TokKind::Mut { self.bump(); true } else { false };
        let TokKind::Ident(name) = self.bump().kind else {
            self.err("E0217", "Expected static variable name");
            return None;
        };
        if self.current().kind != TokKind::Colon {
            self.err("E0218", "Expected `:` in static declaration");
            return None;
        }
        self.bump();
        let ty = self.parse_type();
        let value = if self.current().kind == TokKind::Eq {
            self.bump();
            self.parse_expr()
        } else {
            None
        };
        Some(StaticDecl { is_pub, is_mut, name, ty, value })
    }

    fn parse_extern_fn(&mut self) -> Option<ExternFnDecl> {
        self.bump(); // extern
        if let TokKind::Str(_) = self.current().kind {
            self.bump();
        }
        if self.current().kind != TokKind::Fn {
            self.err("E0201", "Expected `fn` after `extern`");
            return None;
        }
        self.bump();
        let TokKind::Ident(name) = self.bump().kind else {
            self.err("E0202", "Expected extern function name");
            return None;
        };
        let (params, is_variadic) = self.parse_params(None);
        let ret_type = if self.current().kind == TokKind::Arrow {
            self.bump();
            self.parse_type()
        } else {
            TypeExpr::Void
        };
        Some(ExternFnDecl { name, params, ret_type, is_variadic })
    }

    fn parse_params(&mut self, impl_target: Option<&str>) -> (Vec<(String, TypeExpr)>, bool) {
        let mut params = Vec::new();
        let mut is_variadic = false;
        if self.current().kind == TokKind::LParen {
            self.bump();
            while self.current().kind != TokKind::RParen
                && self.current().kind != TokKind::Arrow
                && self.current().kind != TokKind::LBrace
                && self.current().kind != TokKind::Eof
            {
                let before = self.pos;
                if self.current().kind == TokKind::DotDotDot {
                    self.bump();
                    is_variadic = true;
                    break;
                }
                // Handle &self, &mut self, self
                if self.current().kind == TokKind::Amp {
                    self.bump();
                    if self.current().kind == TokKind::Mut { self.bump(); }
                    if self.current().kind == TokKind::SelfVal {
                        self.bump();
                        let tname = impl_target.unwrap_or("Self").to_string();
                        params.push(("self".into(), TypeExpr::Ptr(Box::new(TypeExpr::Named(tname)))));
                        if self.current().kind == TokKind::Comma { self.bump(); }
                        continue;
                    }
                }
                if self.current().kind == TokKind::SelfVal {
                    self.bump();
                    let ty = if self.current().kind == TokKind::Colon {
                        self.bump();
                        self.parse_type()
                    } else {
                        let tname = impl_target.unwrap_or("Self").to_string();
                        TypeExpr::Ptr(Box::new(TypeExpr::Named(tname)))
                    };
                    params.push(("self".into(), ty));
                    if self.current().kind == TokKind::Comma { self.bump(); }
                    continue;
                }
                if let TokKind::Ident(p) = self.current().kind.clone() {
                    self.bump();
                    let ty = if self.current().kind == TokKind::Colon {
                        self.bump();
                        self.parse_type()
                    } else {
                        TypeExpr::I64
                    };
                    params.push((p, ty));
                } else {
                    self.err("E0204", format!("Expected parameter name, found {:?}", self.current().kind));
                    break;
                }
                if self.current().kind == TokKind::Comma { self.bump(); }
                if self.pos == before && self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
                    self.bump();
                }
            }
            if self.current().kind == TokKind::RParen {
                self.bump();
            } else {
                self.err("E0204", "Unclosed `(` in parameter list");
            }
        }
        (params, is_variadic)
    }

    fn parse_fn(
        &mut self,
        is_pub: bool,
        is_no_mangle: bool,
        is_export_c: bool,
        is_test: bool,
        impl_target: Option<&str>,
    ) -> Option<FnDecl> {
        let mut is_pure = false;
        let mut is_async = false;
        loop {
            match self.current().kind {
                TokKind::Pure => { self.bump(); is_pure = true; }
                TokKind::Async => { self.bump(); is_async = true; }
                _ => break,
            }
        }
        if self.current().kind != TokKind::Fn {
            self.err("E0201", "Expected `fn`");
            return None;
        }
        self.bump();
        let name = match self.bump().kind {
            TokKind::Ident(n) => n,
            _ => { self.err("E0202", "Expected function name"); return None; }
        };
        let generics = self.parse_generic_params();
        let (params, _) = self.parse_params(impl_target);
        let ret_type = if self.current().kind == TokKind::Arrow {
            self.bump();
            self.parse_type()
        } else {
            TypeExpr::Void
        };
        let mut effects = Vec::new();
        let mut pre_conds = Vec::new();
        let mut post_conds = Vec::new();
        self.skip_sep();
        loop {
            match self.current().kind {
                TokKind::Effects => {
                    self.bump();
                    if self.current().kind == TokKind::LBracket {
                        self.bump();
                        while self.current().kind != TokKind::RBracket && self.current().kind != TokKind::Eof {
                            if let TokKind::Ident(eff) = self.bump().kind {
                                effects.push(eff);
                            }
                            if self.current().kind == TokKind::Comma { self.bump(); }
                        }
                        if self.current().kind == TokKind::RBracket { self.bump(); }
                    }
                    self.skip_sep();
                }
                TokKind::Pre => {
                    self.bump();
                    if self.current().kind == TokKind::LBrace {
                        self.bump();
                        self.skip_sep();
                        if let Some(cond) = self.parse_expr() {
                            pre_conds.push(cond);
                        }
                        self.skip_sep();
                        if self.current().kind == TokKind::RBrace { self.bump(); }
                    }
                    self.skip_sep();
                }
                TokKind::Post => {
                    self.bump();
                    let res_name = if self.current().kind == TokKind::LParen {
                        self.bump();
                        let nm = match self.bump().kind {
                            TokKind::Ident(s) if s != "_" => Some(s),
                            _ => None,
                        };
                        if self.current().kind == TokKind::RParen { self.bump(); }
                        nm
                    } else {
                        None
                    };
                    if self.current().kind == TokKind::LBrace {
                        self.bump();
                        self.skip_sep();
                        if let Some(cond) = self.parse_expr() {
                            post_conds.push((res_name, cond));
                        }
                        self.skip_sep();
                        if self.current().kind == TokKind::RBrace { self.bump(); }
                    }
                    self.skip_sep();
                }
                _ => break,
            }
        }
        let stmts = self.parse_block();
        Some(FnDecl {
            is_pub, is_pure, is_async, is_no_mangle, is_export_c, is_test,
            name, generics, params, ret_type, effects, pre_conds, post_conds, stmts,
        })
    }

    fn parse_block(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        if self.current().kind != TokKind::LBrace {
            self.err("E0203", "Expected `{`");
            return stmts;
        }
        self.bump();
        self.skip_sep();
        while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
            let before = self.pos;
            if let Some(s) = self.parse_stmt() {
                stmts.push(s);
            } else {
                self.synchronize_stmt();
            }
            if self.pos == before && self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                self.bump();
            }
            self.skip_sep();
        }
        if self.current().kind == TokKind::RBrace {
            self.bump();
        } else {
            self.err("E0204", "Unclosed `{`");
        }
        stmts
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        match self.current().kind.clone() {
            TokKind::Let => {
                self.bump();
                let is_mut = if self.current().kind == TokKind::Mut { self.bump(); true } else { false };
                let TokKind::Ident(name) = self.bump().kind else {
                    self.err("E0205", "Expected name after `let`");
                    return None;
                };
                let ty = if self.current().kind == TokKind::Colon {
                    self.bump();
                    Some(self.parse_type())
                } else {
                    None
                };
                if self.current().kind != TokKind::Eq {
                    self.err("E0206", "Expected `=`");
                    return None;
                }
                self.bump();
                Some(Stmt::Let { name, is_mut, ty, value: self.parse_expr()? })
            }
            TokKind::Arena => {
                self.bump();
                let TokKind::Ident(name) = self.bump().kind else {
                    self.err("E0228", "Expected arena name after `arena`");
                    return None;
                };
                let mut size_bytes = Expr::Int(1024 * 1024);
                if self.current().kind == TokKind::LParen {
                    self.bump();
                    if matches!(self.current().kind, TokKind::Ident(_)) && self.peek_at(1).kind == TokKind::Colon {
                        self.bump();
                        self.bump();
                    }
                    if let Some(e) = self.parse_expr() {
                        size_bytes = e;
                    }
                    if self.current().kind == TokKind::RParen { self.bump(); }
                }
                self.skip_newlines();
                let body = self.parse_block();
                Some(Stmt::Arena { name, size_bytes, body })
            }
            TokKind::Return => {
                self.bump();
                if matches!(self.current().kind, TokKind::Newline | TokKind::RBrace | TokKind::Semicolon | TokKind::Eof) {
                    Some(Stmt::Return(None))
                } else {
                    Some(Stmt::Return(self.parse_expr()))
                }
            }
            TokKind::Break => { self.bump(); Some(Stmt::Break) }
            TokKind::Continue => { self.bump(); Some(Stmt::Continue) }
            TokKind::Unsafe => {
                self.bump();
                self.skip_newlines();
                Some(Stmt::Unsafe(self.parse_block()))
            }
            TokKind::If => {
                self.bump();
                if self.current().kind == TokKind::Let {
                    self.bump();
                    let pat = self.parse_pattern()?;
                    if self.current().kind == TokKind::Eq {
                        self.bump();
                    } else {
                        self.err("E0206", "Expected `=` in `if let`");
                    }
                    let prev = self.allow_struct_lit;
                    self.allow_struct_lit = false;
                    let scrut = self.parse_expr();
                    self.allow_struct_lit = prev;
                    let scrut = scrut?;
                    self.skip_newlines();
                    let then_body = self.parse_block();
                    self.skip_newlines();
                    let else_body = if self.current().kind == TokKind::Else {
                        self.bump();
                        self.skip_newlines();
                        if self.current().kind == TokKind::If {
                            vec![self.parse_stmt()?]
                        } else {
                            self.parse_block()
                        }
                    } else {
                        Vec::new()
                    };
                    return Some(Stmt::Match {
                        expr: scrut,
                        arms: vec![
                            MatchArm { pat, guard: None, body: then_body },
                            MatchArm { pat: Pattern::Wildcard, guard: None, body: else_body },
                        ],
                    });
                }
                let prev = self.allow_struct_lit;
                self.allow_struct_lit = false;
                let cond = self.parse_expr();
                self.allow_struct_lit = prev;
                let cond = cond?;
                self.skip_newlines();
                let then_body = self.parse_block();
                self.skip_newlines();
                let else_body = if self.current().kind == TokKind::Else {
                    self.bump();
                    self.skip_newlines();
                    if self.current().kind == TokKind::If {
                        vec![self.parse_stmt()?]
                    } else {
                        self.parse_block()
                    }
                } else {
                    Vec::new()
                };
                Some(Stmt::If { cond, then_body, else_body })
            }
            TokKind::While => {
                self.bump();
                if self.current().kind == TokKind::Let {
                    self.bump();
                    let pat = self.parse_pattern()?;
                    if self.current().kind == TokKind::Eq {
                        self.bump();
                    } else {
                        self.err("E0206", "Expected `=` in `while let`");
                    }
                    let prev = self.allow_struct_lit;
                    self.allow_struct_lit = false;
                    let scrut = self.parse_expr();
                    self.allow_struct_lit = prev;
                    let scrut = scrut?;
                    self.skip_newlines();
                    let body = self.parse_block();
                    return Some(Stmt::Loop {
                        body: vec![Stmt::Match {
                            expr: scrut,
                            arms: vec![
                                MatchArm { pat, guard: None, body },
                                MatchArm { pat: Pattern::Wildcard, guard: None, body: vec![Stmt::Break] },
                            ],
                        }],
                    });
                }
                let prev = self.allow_struct_lit;
                self.allow_struct_lit = false;
                let cond = self.parse_expr();
                self.allow_struct_lit = prev;
                let cond = cond?;
                self.skip_newlines();
                Some(Stmt::While { cond, body: self.parse_block() })
            }
            TokKind::Loop => {
                self.bump();
                self.skip_newlines();
                Some(Stmt::Loop { body: self.parse_block() })
            }
            TokKind::For => {
                self.bump();
                let TokKind::Ident(var) = self.bump().kind else {
                    self.err("E0219", "Expected loop variable after `for`");
                    return None;
                };
                if self.current().kind != TokKind::In {
                    self.err("E0220", "Expected `in` in `for` loop");
                    return None;
                }
                self.bump();
                let prev = self.allow_struct_lit;
                self.allow_struct_lit = false;
                let start = self.parse_expr();
                let end = if self.current().kind == TokKind::DotDot {
                    self.bump();
                    self.parse_expr()
                } else {
                    self.err("E0221", "Expected `..` range in `for` loop");
                    None
                };
                self.allow_struct_lit = prev;
                let (start, end) = (start?, end?);
                self.skip_newlines();
                Some(Stmt::For { var, start, end, body: self.parse_block() })
            }
            TokKind::Match => {
                self.bump();
                let (expr, arms) = self.parse_match_common()?;
                Some(Stmt::Match { expr, arms })
            }
            _ => {
                let lhs = self.parse_expr()?;
                let assign_op = match self.current().kind {
                    TokKind::Eq => Some("="),
                    TokKind::PlusEq => Some("+="),
                    TokKind::MinusEq => Some("-="),
                    TokKind::StarEq => Some("*="),
                    TokKind::SlashEq => Some("/="),
                    TokKind::PercentEq => Some("%="),
                    TokKind::PipeEq => Some("|="),
                    TokKind::AmpEq => Some("&="),
                    TokKind::CaretEq => Some("^="),
                    TokKind::ShlEq => Some("<<="),
                    TokKind::ShrEq => Some(">>="),
                    _ => None,
                };
                if let Some(op) = assign_op {
                    self.bump();
                    let value = self.parse_expr()?;
                    Some(Stmt::Assign { target: lhs, op, value })
                } else {
                    Some(Stmt::Expr(lhs))
                }
            }
        }
    }

    fn parse_match_common(&mut self) -> Option<(Expr, Vec<MatchArm>)> {
        let prev = self.allow_struct_lit;
        self.allow_struct_lit = false;
        let expr = self.parse_expr();
        self.allow_struct_lit = prev;
        let expr = expr?;
        self.skip_newlines();
        if self.current().kind != TokKind::LBrace {
            self.err("E0203", "Expected `{` in match");
            return None;
        }
        self.bump();
        self.skip_sep();
        let mut arms = Vec::new();
        while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
            let before = self.pos;
            let Some(pat) = self.parse_pattern() else {
                self.synchronize_stmt();
                self.skip_sep();
                continue;
            };
            let guard = if self.current().kind == TokKind::If {
                self.bump();
                let p2 = self.allow_struct_lit;
                self.allow_struct_lit = false;
                let g = self.parse_expr();
                self.allow_struct_lit = p2;
                g
            } else {
                None
            };
            if self.current().kind == TokKind::FatArrow {
                self.bump();
            } else {
                self.err("E0222", "Expected `=>` in match arm");
            }
            self.skip_newlines();
            let body = if self.current().kind == TokKind::LBrace {
                self.parse_block()
            } else if let Some(s) = self.parse_stmt() {
                vec![s]
            } else {
                self.synchronize_stmt();
                Vec::new()
            };
            arms.push(MatchArm { pat, guard, body });
            if self.current().kind == TokKind::Comma { self.bump(); }
            if self.pos == before && self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                self.bump();
            }
            self.skip_sep();
        }
        if self.current().kind == TokKind::RBrace { self.bump(); } else { self.err("E0204", "Unclosed `{` in match"); }
        Some((expr, arms))
    }

    fn parse_pattern(&mut self) -> Option<Pattern> {
        match self.current().kind.clone() {
            TokKind::Ident(s) if s == "_" => {
                self.bump();
                Some(Pattern::Wildcard)
            }
            TokKind::Int(v) => {
                self.bump();
                Some(Pattern::Literal(Expr::Int(v)))
            }
            TokKind::Minus => {
                self.bump();
                if let TokKind::Int(v) = self.bump().kind {
                    Some(Pattern::Literal(Expr::Int(-v)))
                } else {
                    self.err("E0209", "Expected integer after `-` in pattern");
                    None
                }
            }
            TokKind::True => {
                self.bump();
                Some(Pattern::Literal(Expr::Bool(true)))
            }
            TokKind::False => {
                self.bump();
                Some(Pattern::Literal(Expr::Bool(false)))
            }
            TokKind::Char(c) => {
                self.bump();
                Some(Pattern::Literal(Expr::Char(c)))
            }
            TokKind::Str(s) => {
                self.bump();
                Some(Pattern::Literal(Expr::Str(s)))
            }
            TokKind::Ident(name) => {
                self.bump();
                if self.current().kind == TokKind::ColonColon {
                    self.bump();
                    let TokKind::Ident(variant) = self.bump().kind else {
                        self.err("E0224", "Expected variant name after `::` in pattern");
                        return None;
                    };
                    let (bindings, field_bindings) = self.parse_pattern_payload();
                    return Some(Pattern::Variant {
                        enum_name: Some(name),
                        variant,
                        bindings,
                        field_bindings,
                    });
                }
                if matches!(name.as_str(), "Some" | "Ok" | "Err" | "Ready") && self.current().kind == TokKind::LParen {
                    let enum_name = if name == "Some" {
                        "Option"
                    } else if name == "Ready" {
                        "Poll"
                    } else {
                        "Result"
                    };
                    let (bindings, field_bindings) = self.parse_pattern_payload();
                    return Some(Pattern::Variant {
                        enum_name: Some(enum_name.into()),
                        variant: name,
                        bindings,
                        field_bindings,
                    });
                }
                if name == "None" || name == "Pending" {
                    let enum_name = if name == "Pending" { "Poll" } else { "Option" };
                    return Some(Pattern::Variant {
                        enum_name: Some(enum_name.into()),
                        variant: name,
                        bindings: Vec::new(),
                        field_bindings: Vec::new(),
                    });
                }
                if self.current().kind == TokKind::LParen || self.current().kind == TokKind::LBrace {
                    let (bindings, field_bindings) = self.parse_pattern_payload();
                    return Some(Pattern::Variant {
                        enum_name: None,
                        variant: name,
                        bindings,
                        field_bindings,
                    });
                }
                Some(Pattern::Binding(name))
            }
            other => {
                self.err("E0209", format!("Expected pattern, found {:?}", other));
                None
            }
        }
    }

    fn parse_pattern_payload(&mut self) -> (Vec<String>, Vec<(String, String)>) {
        let mut bindings = Vec::new();
        let mut field_bindings = Vec::new();
        if self.current().kind == TokKind::LParen {
            self.bump();
            while self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
                if let TokKind::Ident(b) = self.bump().kind {
                    bindings.push(b);
                }
                if self.current().kind == TokKind::Comma { self.bump(); } else { break; }
            }
            if self.current().kind == TokKind::RParen { self.bump(); }
        } else if self.current().kind == TokKind::LBrace {
            self.bump();
            self.skip_sep();
            while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                let TokKind::Ident(fname) = self.bump().kind else { break; };
                let bname = if self.current().kind == TokKind::Colon {
                    self.bump();
                    if let TokKind::Ident(b) = self.bump().kind { b } else { fname.clone() }
                } else {
                    fname.clone()
                };
                field_bindings.push((fname, bname));
                if self.current().kind == TokKind::Comma { self.bump(); }
                self.skip_sep();
            }
            if self.current().kind == TokKind::RBrace { self.bump(); }
        }
        (bindings, field_bindings)
    }

    fn parse_call_args(&mut self) -> Vec<(Option<String>, Expr)> {
        let mut args = Vec::new();
        if self.current().kind != TokKind::LParen {
            return args;
        }
        self.bump();
        let prev = self.allow_struct_lit;
        self.allow_struct_lit = true;
        while self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
            let before = self.pos;
            let label = if matches!(self.current().kind, TokKind::Ident(_))
                && self.peek_at(1).kind == TokKind::Colon
            {
                let TokKind::Ident(l) = self.bump().kind else { unreachable!() };
                self.bump();
                Some(l)
            } else {
                None
            };
            if let Some(a) = self.parse_expr() {
                args.push((label, a));
            }
            if self.current().kind == TokKind::Comma { self.bump(); }
            if self.pos == before && self.current().kind != TokKind::RParen && self.current().kind != TokKind::Eof {
                self.bump();
            }
        }
        self.allow_struct_lit = prev;
        if self.current().kind == TokKind::RParen { self.bump(); }
        args
    }

    fn parse_expr(&mut self) -> Option<Expr> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_and()?;
        while self.current().kind == TokKind::OrOr {
            self.bump();
            lhs = Expr::Binary { op: "||", lhs: Box::new(lhs), rhs: Box::new(self.parse_and()?) };
        }
        Some(lhs)
    }

    fn parse_and(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_bitor()?;
        while self.current().kind == TokKind::AndAnd {
            self.bump();
            lhs = Expr::Binary { op: "&&", lhs: Box::new(lhs), rhs: Box::new(self.parse_bitor()?) };
        }
        Some(lhs)
    }

    fn parse_bitor(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_bitxor()?;
        while self.current().kind == TokKind::Pipe {
            self.bump();
            lhs = Expr::Binary { op: "|", lhs: Box::new(lhs), rhs: Box::new(self.parse_bitxor()?) };
        }
        Some(lhs)
    }

    fn parse_bitxor(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_bitand()?;
        while self.current().kind == TokKind::Caret {
            self.bump();
            lhs = Expr::Binary { op: "^", lhs: Box::new(lhs), rhs: Box::new(self.parse_bitand()?) };
        }
        Some(lhs)
    }

    fn parse_bitand(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_eq()?;
        while self.current().kind == TokKind::Amp {
            self.bump();
            lhs = Expr::Binary { op: "&", lhs: Box::new(lhs), rhs: Box::new(self.parse_eq()?) };
        }
        Some(lhs)
    }

    fn parse_eq(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_cmp()?;
        while matches!(self.current().kind, TokKind::EqEq | TokKind::BangEq) {
            let op = match self.bump().kind {
                TokKind::EqEq => "==",
                TokKind::BangEq => "!=",
                _ => unreachable!(),
            };
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(self.parse_cmp()?) };
        }
        Some(lhs)
    }

    fn parse_cmp(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_shift()?;
        while matches!(self.current().kind, TokKind::Lt | TokKind::LtEq | TokKind::Gt | TokKind::GtEq) {
            let op = match self.bump().kind {
                TokKind::Lt => "<",
                TokKind::LtEq => "<=",
                TokKind::Gt => ">",
                TokKind::GtEq => ">=",
                _ => unreachable!(),
            };
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(self.parse_shift()?) };
        }
        Some(lhs)
    }

    fn parse_shift(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_add()?;
        while matches!(self.current().kind, TokKind::Shl | TokKind::Shr) {
            let op = match self.bump().kind {
                TokKind::Shl => "<<",
                TokKind::Shr => ">>",
                _ => unreachable!(),
            };
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(self.parse_add()?) };
        }
        Some(lhs)
    }

    fn parse_add(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_mul()?;
        while matches!(self.current().kind, TokKind::Plus | TokKind::Minus) {
            let op = match self.bump().kind {
                TokKind::Plus => "+",
                TokKind::Minus => "-",
                _ => unreachable!(),
            };
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(self.parse_mul()?) };
        }
        Some(lhs)
    }

    fn parse_mul(&mut self) -> Option<Expr> {
        let mut lhs = self.parse_cast()?;
        while matches!(self.current().kind, TokKind::Star | TokKind::Slash | TokKind::Percent | TokKind::At) {
            let op = match self.bump().kind {
                TokKind::Star => "*",
                TokKind::Slash => "/",
                TokKind::Percent => "%",
                TokKind::At => "@",
                _ => unreachable!(),
            };
            lhs = Expr::Binary { op, lhs: Box::new(lhs), rhs: Box::new(self.parse_cast()?) };
        }
        Some(lhs)
    }

    fn parse_cast(&mut self) -> Option<Expr> {
        let mut expr = self.parse_unary()?;
        while self.current().kind == TokKind::As {
            self.bump();
            let ty = self.parse_type();
            expr = Expr::Cast { expr: Box::new(expr), ty };
        }
        Some(expr)
    }

    fn parse_unary(&mut self) -> Option<Expr> {
        match self.current().kind {
            TokKind::Minus => { self.bump(); Some(Expr::Unary { op: "-", operand: Box::new(self.parse_unary()?) }) }
            TokKind::Bang => { self.bump(); Some(Expr::Unary { op: "!", operand: Box::new(self.parse_unary()?) }) }
            TokKind::Tilde => { self.bump(); Some(Expr::Unary { op: "~", operand: Box::new(self.parse_unary()?) }) }
            TokKind::Star => { self.bump(); Some(Expr::Unary { op: "*", operand: Box::new(self.parse_unary()?) }) }
            TokKind::Amp => {
                self.bump();
                if self.current().kind == TokKind::Mut {
                    self.bump();
                    Some(Expr::Unary { op: "&mut", operand: Box::new(self.parse_unary()?) })
                } else {
                    Some(Expr::Unary { op: "&", operand: Box::new(self.parse_unary()?) })
                }
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Option<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.current().kind {
                TokKind::Dot => {
                    self.bump();
                    let TokKind::Ident(field) = self.bump().kind else {
                        self.err("E0223", "Expected field or method name after `.`");
                        return None;
                    };
                    if field == "await" && self.current().kind != TokKind::LParen {
                        expr = Expr::Await(Box::new(expr));
                    } else if self.current().kind == TokKind::LParen {
                        let args = self.parse_call_args();
                        expr = Expr::MethodCall { receiver: Box::new(expr), method: field, args };
                    } else {
                        expr = Expr::Field { base: Box::new(expr), field };
                    }
                }
                TokKind::Question => {
                    self.bump();
                    expr = Expr::Try(Box::new(expr));
                }
                TokKind::LBracket => {
                    self.bump();
                    let prev = self.allow_struct_lit;
                    self.allow_struct_lit = true;
                    if self.current().kind == TokKind::DotDot {
                        self.bump();
                        let end = if self.current().kind != TokKind::RBracket {
                            Some(Box::new(self.parse_expr()?))
                        } else {
                            None
                        };
                        self.allow_struct_lit = prev;
                        if self.current().kind == TokKind::RBracket { self.bump(); }
                        expr = Expr::Slice { base: Box::new(expr), start: None, end };
                    } else {
                        let idx1 = self.parse_expr()?;
                        if self.current().kind == TokKind::DotDot {
                            self.bump();
                            let end = if self.current().kind != TokKind::RBracket {
                                Some(Box::new(self.parse_expr()?))
                            } else {
                                None
                            };
                            self.allow_struct_lit = prev;
                            if self.current().kind == TokKind::RBracket { self.bump(); }
                            expr = Expr::Slice { base: Box::new(expr), start: Some(Box::new(idx1)), end };
                        } else if self.current().kind == TokKind::Comma {
                            self.bump();
                            let idx2 = self.parse_expr()?;
                            self.allow_struct_lit = prev;
                            if self.current().kind == TokKind::RBracket { self.bump(); }
                            expr = Expr::MultiIndex { base: Box::new(expr), row: Box::new(idx1), col: Box::new(idx2) };
                        } else {
                            self.allow_struct_lit = prev;
                            if self.current().kind == TokKind::RBracket { self.bump(); }
                            expr = Expr::Index { base: Box::new(expr), index: Box::new(idx1) };
                        }
                    }
                }
                _ => break,
            }
        }
        Some(expr)
    }

    fn parse_primary(&mut self) -> Option<Expr> {
        match self.bump().kind {
            TokKind::Int(v) => Some(Expr::Int(v)),
            TokKind::Int128(v) => Some(Expr::Int128(v)),
            TokKind::Float(v) => Some(Expr::Float(v)),
            TokKind::Float32(v) => Some(Expr::Float32(v)),
            TokKind::True => Some(Expr::Bool(true)),
            TokKind::False => Some(Expr::Bool(false)),
            TokKind::Char(b) => Some(Expr::Char(b)),
            TokKind::Str(s) => Some(Expr::Str(s)),
            TokKind::Match => {
                let (expr, arms) = self.parse_match_common()?;
                Some(Expr::Match { expr: Box::new(expr), arms })
            }
            TokKind::OrOr => {
                let ret_type = if self.current().kind == TokKind::Arrow {
                    self.bump();
                    Some(self.parse_type())
                } else {
                    None
                };
                let body = if self.current().kind == TokKind::LBrace {
                    self.parse_block()
                } else {
                    vec![Stmt::Return(Some(self.parse_expr()?))]
                };
                Some(Expr::Closure { params: Vec::new(), ret_type, body })
            }
            TokKind::Pipe => {
                let mut params = Vec::new();
                while self.current().kind != TokKind::Pipe && self.current().kind != TokKind::Eof {
                    let before = self.pos;
                    if let TokKind::Ident(pname) = self.current().kind.clone() {
                        self.bump();
                        let pty = if self.current().kind == TokKind::Colon {
                            self.bump();
                            Some(self.parse_type())
                        } else {
                            None
                        };
                        params.push((pname, pty));
                    } else {
                        self.err("E0233", "Expected closure parameter name");
                        break;
                    }
                    if self.current().kind == TokKind::Comma {
                        self.bump();
                    } else {
                        break;
                    }
                    if self.pos == before && self.current().kind != TokKind::Pipe && self.current().kind != TokKind::Eof {
                        self.bump();
                    }
                }
                if self.current().kind == TokKind::Pipe {
                    self.bump();
                } else {
                    self.err("E0234", "Expected closing `|` in closure");
                }
                let ret_type = if self.current().kind == TokKind::Arrow {
                    self.bump();
                    Some(self.parse_type())
                } else {
                    None
                };
                let body = if self.current().kind == TokKind::LBrace {
                    self.parse_block()
                } else {
                    vec![Stmt::Return(Some(self.parse_expr()?))]
                };
                Some(Expr::Closure { params, ret_type, body })
            }
            TokKind::SelfVal => Some(Expr::Ident("self".into())),
            TokKind::Ident(name) => {
                let mut type_args = Vec::new();
                if self.current().kind == TokKind::ColonColon && self.peek_at(1).kind == TokKind::Lt {
                    self.bump(); // ::
                    type_args = self.parse_type_arg_list();
                }
                if self.current().kind == TokKind::ColonColon {
                    self.bump();
                    let TokKind::Ident(member) = self.bump().kind else {
                        self.err("E0224", "Expected identifier after `::`");
                        return None;
                    };
                    let mut m_type_args = type_args;
                    if self.current().kind == TokKind::ColonColon && self.peek_at(1).kind == TokKind::Lt {
                        self.bump();
                        m_type_args = self.parse_type_arg_list();
                    }
                    if self.known_enums.contains(&name) {
                        if self.current().kind == TokKind::LParen {
                            let tuple_args = self.parse_call_args().into_iter().map(|(_, e)| e).collect();
                            return Some(Expr::EnumLit {
                                enum_name: Some(name),
                                variant: member,
                                type_args: m_type_args,
                                tuple_args,
                                struct_fields: Vec::new(),
                            });
                        }
                        if self.allow_struct_lit && self.current().kind == TokKind::LBrace {
                            self.bump();
                            self.skip_sep();
                            let mut struct_fields = Vec::new();
                            while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                                let TokKind::Ident(fname) = self.bump().kind else {
                                    self.err("E0225", "Expected field name in enum struct literal");
                                    break;
                                };
                                if self.current().kind == TokKind::Colon { self.bump(); }
                                let fval = self.parse_expr()?;
                                struct_fields.push((fname, fval));
                                if self.current().kind == TokKind::Comma { self.bump(); }
                                self.skip_sep();
                            }
                            if self.current().kind == TokKind::RBrace { self.bump(); }
                            return Some(Expr::EnumLit {
                                enum_name: Some(name),
                                variant: member,
                                type_args: m_type_args,
                                tuple_args: Vec::new(),
                                struct_fields,
                            });
                        }
                        if self.tagged_enums.contains(&name) || !m_type_args.is_empty() {
                            return Some(Expr::EnumLit {
                                enum_name: Some(name),
                                variant: member,
                                type_args: m_type_args,
                                tuple_args: Vec::new(),
                                struct_fields: Vec::new(),
                            });
                        }
                        return Some(Expr::Path { base: name, member });
                    }
                    if self.current().kind == TokKind::LParen {
                        let args = self.parse_call_args();
                        return Some(Expr::Call { callee: format!("{}__{}", name, member), type_args: m_type_args, args });
                    }
                    return Some(Expr::Path { base: name, member });
                }
                if name == "sizeof" && self.current().kind == TokKind::LParen {
                    self.bump();
                    let ty = self.parse_type();
                    if self.current().kind == TokKind::RParen {
                        self.bump();
                    }
                    return Some(Expr::SizeOf(ty));
                }
                if matches!(name.as_str(), "Some" | "Ok" | "Err" | "Ready") && self.current().kind == TokKind::LParen {
                    let enum_name = if name == "Some" {
                        "Option"
                    } else if name == "Ready" {
                        "Poll"
                    } else {
                        "Result"
                    };
                    let tuple_args = self.parse_call_args().into_iter().map(|(_, e)| e).collect();
                    return Some(Expr::EnumLit {
                        enum_name: Some(enum_name.into()),
                        variant: name,
                        type_args,
                        tuple_args,
                        struct_fields: Vec::new(),
                    });
                }
                if (name == "None" || name == "Pending") && self.current().kind != TokKind::LParen {
                    let enum_name = if name == "Pending" { "Poll" } else { "Option" };
                    return Some(Expr::EnumLit {
                        enum_name: Some(enum_name.into()),
                        variant: name,
                        type_args,
                        tuple_args: Vec::new(),
                        struct_fields: Vec::new(),
                    });
                }
                if self.current().kind == TokKind::LParen {
                    let args = self.parse_call_args();
                    Some(Expr::Call { callee: name, type_args, args })
                } else if self.allow_struct_lit && self.current().kind == TokKind::LBrace {
                    self.bump();
                    self.skip_sep();
                    let mut fields = Vec::new();
                    while self.current().kind != TokKind::RBrace && self.current().kind != TokKind::Eof {
                        let TokKind::Ident(fname) = self.bump().kind else {
                            self.err("E0225", "Expected field name in struct literal");
                            break;
                        };
                        if self.current().kind == TokKind::Colon { self.bump(); }
                        let fval = self.parse_expr()?;
                        fields.push((fname, fval));
                        if self.current().kind == TokKind::Comma { self.bump(); }
                        self.skip_sep();
                    }
                    if self.current().kind == TokKind::RBrace { self.bump(); }
                    Some(Expr::StructLit { name, type_args, fields })
                } else {
                    Some(Expr::Ident(name))
                }
            }
            TokKind::LBracket => {
                if self.current().kind == TokKind::RBracket {
                    self.bump();
                    return Some(Expr::ArrayLit(Vec::new()));
                }
                let first = self.parse_expr()?;
                if self.current().kind == TokKind::Semicolon {
                    self.bump();
                    let len = match self.bump().kind {
                        TokKind::Int(n) if n >= 0 => n as usize,
                        _ => 0,
                    };
                    if self.current().kind == TokKind::RBracket { self.bump(); }
                    Some(Expr::ArrayRepeat { value: Box::new(first), len })
                } else {
                    let mut items = vec![first];
                    while self.current().kind == TokKind::Comma {
                        self.bump();
                        if self.current().kind == TokKind::RBracket { break; }
                        items.push(self.parse_expr()?);
                    }
                    if self.current().kind == TokKind::RBracket { self.bump(); }
                    Some(Expr::ArrayLit(items))
                }
            }
            TokKind::LParen => {
                let prev = self.allow_struct_lit;
                self.allow_struct_lit = true;
                let inner = self.parse_expr()?;
                self.allow_struct_lit = prev;
                if self.current().kind == TokKind::RParen { self.bump(); }
                Some(inner)
            }
            other => {
                self.err("E0209", format!("Expected expression, found {:?}", other));
                None
            }
        }
    }
}

pub fn parse_source(src: &str) -> (Program, Vec<Diagnostic>) {
    let (tokens, lex_diags) = Lexer::new(src).tokenize();
    Parser::new(tokens, lex_diags).parse_program()
}

pub struct ParseTimings {
    pub lex_ms: f64,
    pub parse_ms: f64,
}

pub fn parse_file(path: &Path) -> Result<(Program, Vec<Diagnostic>), String> {
    crate::modules::load_program_graph(path)
}

pub fn parse_file_timed(path: &Path) -> Result<(Program, Vec<Diagnostic>, ParseTimings), String> {
    let (prog, diags, lex_ms, parse_ms) = crate::modules::load_program_graph_timed(path)?;
    Ok((prog, diags, ParseTimings { lex_ms, parse_ms }))
}

pub fn resolve_std_module(mod_path: &str) -> Option<PathBuf> {
    let rel_sub = mod_path.replace("::", "/");
    let rel = format!("std/{}.fef9", rel_sub);
    let rel_mod = format!("std/{}/mod.fef9", rel_sub);
    for candidate_rel in [&rel, &rel_mod] {
        if let Ok(exe) = std::env::current_exe() {
            let mut dir_opt = exe.parent();
            for _ in 0..4 {
                if let Some(dir) = dir_opt {
                    let cand = dir.join(candidate_rel);
                    if cand.exists() {
                        return Some(cand);
                    }
                    dir_opt = dir.parent();
                } else {
                    break;
                }
            }
        }
        if let Some(parent) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
            let repo_std_cand = parent.join(candidate_rel);
            if repo_std_cand.exists() {
                return Some(repo_std_cand);
            }
        }
        let manifest_cand = Path::new(env!("CARGO_MANIFEST_DIR")).join(candidate_rel);
        if manifest_cand.exists() {
            return Some(manifest_cand);
        }
    }
    None
}

#[allow(dead_code)]
fn _parse_file_legacy(path: &Path) -> Result<(Program, Vec<Diagnostic>), String> {
    let mut visited = HashSet::new();
    let mut merged = Program::default();
    let mut all_diags = Vec::new();
    parse_file_inner(path, &mut visited, &mut merged, &mut all_diags)?;
    Ok((merged, all_diags))
}

fn parse_file_inner(
    path: &Path,
    visited: &mut HashSet<PathBuf>,
    merged: &mut Program,
    all_diags: &mut Vec<Diagnostic>,
) -> Result<(), String> {
    let canonical = fs::canonicalize(path)
        .map_err(|e| format!("Failed to resolve `{}`: {}", path.display(), e))?;
    if !visited.insert(canonical.clone()) {
        return Ok(());
    }
    let src = fs::read_to_string(&canonical)
        .map_err(|e| format!("Failed to read `{}`: {}", canonical.display(), e))?;
    merged.source_files.push(canonical.display().to_string());
    let (tokens, lex_diags) = Lexer::new(&src).tokenize();
    let mut parser = Parser::new(tokens, lex_diags);
    let (prog, diags) = parser.parse_program();
    let includes = parser.includes;
    all_diags.extend(diags);

    let parent = canonical.parent().unwrap_or_else(|| Path::new("."));
    for inc in includes {
        let inc_path = parent.join(inc);
        parse_file_inner(&inc_path, visited, merged, all_diags)?;
    }

    // Auto-resolve real pure-FEF9 stdlib modules (utf8, sort, regex, json, arena) when imported
    for imp in &prog.imports {
        if let Some(rest) = imp.strip_prefix("std::") {
            let mod_name = rest.split("::").next().unwrap_or("");
            if matches!(mod_name, "core" | "utf8" | "sort" | "regex" | "json" | "arena") {
                if let Some(std_path) = resolve_std_module(mod_name) {
                    parse_file_inner(&std_path, visited, merged, all_diags)?;
                }
            }
        }
    }

    if merged.module_path.is_empty() && !prog.module_path.is_empty() {
        merged.module_path = prog.module_path;
    }
    merged.imports.extend(prog.imports);
    merged.consts.extend(prog.consts);
    merged.statics.extend(prog.statics);
    merged.structs.extend(prog.structs);
    merged.enums.extend(prog.enums);
    merged.traits.extend(prog.traits);
    merged.extern_fns.extend(prog.extern_fns);
    merged.impls.extend(prog.impls);
    merged.functions.extend(prog.functions);
    Ok(())
}

#[allow(dead_code)]
fn _resolve_std_module_unused(mod_name: &str) -> Option<PathBuf> {
    let rel = format!("std/{}.fef9", mod_name);
    if let Ok(exe) = std::env::current_exe() {
        let mut dir_opt = exe.parent();
        for _ in 0..4 {
            if let Some(dir) = dir_opt {
                let cand = dir.join(&rel);
                if cand.exists() {
                    return Some(cand);
                }
                dir_opt = dir.parent();
            } else {
                break;
            }
        }
    }
    let manifest_cand = Path::new(env!("CARGO_MANIFEST_DIR")).join(&rel);
    if manifest_cand.exists() {
        return Some(manifest_cand);
    }
    None
}
