use std::fs;
use std::path::Path;

use crate::channel::SessionAction;
use crate::error::ParserError::{self, *};
use crate::syntax::{CmlTerm, SessionTerm, Type, Value};

#[derive(Debug, Clone, PartialEq)]
enum Token {
    // Punctuation
    LParen,
    RParen,
    LBrace,
    RBrace,
    Lt,
    Gt,
    Dot,
    Comma,
    Semi,
    Pipe,
    PipePipe,
    Colon,
    // Operators
    Plus,
    Eq,
    EqEq,
    ThinArrow,
    FatArrow,
    Bang,
    Oplus,
    Amp,
    // Keywords
    FunKw,
    FixKw,
    IfKw,
    ThenKw,
    ElseKw,
    RefKw,
    GetKw,
    SetKw,
    NewKw,
    SendKw,
    RecvKw,
    SelectKw,
    OfferKw,
    LinkKw,
    EndKw,
    RecKw,
    // keywords (types)
    UnitTy,
    IntTy,
    BoolTy,
    ChannelTy,
    // atoms
    TrueKw,
    FalseKw,
    Ident(String),
    IntKw(i64),
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    n: usize,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            s: src.as_bytes(),
            i: 0,
            n: src.len(),
            line: 1,
            col: 1,
        }
    }

    fn peek(&self) -> Option<u8> {
        (self.i < self.n).then(|| self.s[self.i])
    }

    fn bump(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        if c == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn bump_many(&mut self, k: usize) {
        self.i += k;
        self.col += k;
    }

    fn eat_while<F: Fn(u8) -> bool>(&mut self, f: F) -> &'a [u8] {
        let start = self.i;
        while self.i < self.n && f(self.s[self.i]) {
            self.bump();
        }
        &self.s[start..self.i]
    }

    fn match_bytes(&mut self, pat: &[u8]) -> bool {
        if self.i + pat.len() <= self.n && &self.s[self.i..self.i + pat.len()] == pat {
            self.bump_many(pat.len());
            true
        } else {
            false
        }
    }

    fn skip_ws_comments(&mut self, file: &str) -> Result<(), ParserError> {
        loop {
            while let Some(c) = self.peek() {
                if matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
                    self.bump();
                } else {
                    break;
                }
            }

            if self.match_bytes(b"//") {
                while let Some(c) = self.peek() {
                    self.bump();
                    if c == b'\n' {
                        break;
                    }
                }
                continue;
            }

            if self.match_bytes(b"/*") {
                let mut closed = false;
                while self.i < self.n {
                    if self.match_bytes(b"*/") {
                        closed = true;
                        break;
                    }
                    self.bump();
                }
                if !closed {
                    return Err(LexError {
                        file: file.into(),
                        msg: "Unterminated comment".into(),
                        line: self.line,
                        column: self.col,
                    });
                }
                continue;
            }
            break;
        }
        Ok(())
    }

    fn next_token(&mut self, file: &str) -> Result<Option<Cursor>, ParserError> {
        self.skip_ws_comments(file)?;
        let _c = match self.peek() {
            Some(c) => c,
            None => return Ok(None),
        };

        let (start_line, start_col) = (self.line, self.col);

        if self.match_bytes(b"==") {
            return Ok(Some(make(Token::EqEq, start_line, start_col)));
        }

        if self.match_bytes(b"=>") {
            return Ok(Some(make(Token::FatArrow, start_line, start_col)));
        }

        if self.match_bytes(b"->") {
            return Ok(Some(make(Token::ThinArrow, start_line, start_col)));
        }

        if self.match_bytes(b"||") {
            return Ok(Some(make(Token::PipePipe, start_line, start_col)));
        }

        if self.match_bytes(b"&") {
            return Ok(Some(make(Token::Amp, start_line, start_col)));
        }

        if self.match_bytes("⊕".as_bytes()) {
            return Ok(Some(make(Token::Oplus, start_line, start_col)));
        }

        match self.bump().unwrap() {
            b'(' => Ok(Some(make(Token::LParen, start_line, start_col))),
            b')' => Ok(Some(make(Token::RParen, start_line, start_col))),
            b'{' => Ok(Some(make(Token::LBrace, start_line, start_col))),
            b'}' => Ok(Some(make(Token::RBrace, start_line, start_col))),
            b'<' => Ok(Some(make(Token::Lt, start_line, start_col))),
            b'>' => Ok(Some(make(Token::Gt, start_line, start_col))),
            b'.' => Ok(Some(make(Token::Dot, start_line, start_col))),
            b',' => Ok(Some(make(Token::Comma, start_line, start_col))),
            b';' => Ok(Some(make(Token::Semi, start_line, start_col))),
            b'|' => Ok(Some(make(Token::Pipe, start_line, start_col))),
            b':' => Ok(Some(make(Token::Colon, start_line, start_col))),
            b'+' => Ok(Some(make(Token::Plus, start_line, start_col))),
            b'!' => Ok(Some(make(Token::Bang, start_line, start_col))),
            b'=' => Ok(Some(make(Token::Eq, start_line, start_col))),
            d @ b'0'..=b'9' => {
                let mut v = (d - b'0') as i64;
                while let Some(dd @ b'0'..=b'9') = self.peek() {
                    self.bump();
                    v = v * 10 + (dd - b'0') as i64;
                }
                Ok(Some(make(Token::IntKw(v), start_line, start_col)))
            }

            ch if is_ident_start(ch) => {
                let rest = self.eat_while(is_ident_continue);
                let mut s = String::from_utf8(vec![ch]).unwrap();
                s.push_str(std::str::from_utf8(rest).unwrap());
                Ok(Some(make(keyword_or_ident(s), start_line, start_col)))
            }

            other => Err(LexError {
                file: file.into(),
                msg: format!("Invalid character: {}", other as char),
                line: start_line,
                column: start_col,
            }),
        }
    }

    fn tokenize(mut self, file: &str) -> Result<Vec<Cursor>, ParserError> {
        let mut tokens = Vec::new();
        while let Some(tok) = self.next_token(file)? {
            tokens.push(tok);
        }
        Ok(tokens)
    }
}

fn is_ident_start(char: u8) -> bool {
    char.is_ascii_lowercase() || char.is_ascii_uppercase() || char == b'_'
}

fn is_ident_continue(char: u8) -> bool {
    is_ident_start(char) || char.is_ascii_digit()
}

fn keyword_or_ident(string: String) -> Token {
    use Token::*;

    match string.as_str() {
        // terms
        "fun" => FunKw,
        "fix" => FixKw,
        "if" => IfKw,
        "then" => ThenKw,
        "else" => ElseKw,
        "ref" => RefKw,
        "get" => GetKw,
        "set" => SetKw,
        "new" => NewKw,
        "send" => SendKw,
        "recv" => RecvKw,
        "select" => SelectKw,
        "offer" => OfferKw,
        "link" => LinkKw,
        "end" => EndKw,
        "rec" => RecKw,
        "true" => TrueKw,
        "false" => FalseKw,
        // types
        "Unit" => UnitTy,
        "Int" => IntTy,
        "Bool" => BoolTy,
        "Chan" => ChannelTy,

        _ => Ident(string),
    }
}

struct Parser {
    tokens: Vec<Cursor>,
    pos: usize,
    file: String,
}

impl Parser {
    fn new_with_file(tokens: Vec<Cursor>, file: impl Into<String>) -> Self {
        Self {
            tokens,
            pos: 0,
            file: file.into(),
        }
    }

    fn here(&self) -> (usize, usize) {
        if let Some(cur) = self.peek() {
            (cur.line, cur.column)
        } else if let Some(last) = self.tokens.last() {
            (last.line, last.column + 1)
        } else {
            (1, 1)
        }
    }

    fn peek(&self) -> Option<&Cursor> {
        self.tokens.get(self.pos)
    }

    fn peek_kind(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|c| &c.kind)
    }

    fn bump(&mut self) -> Option<Cursor> {
        if self.pos < self.tokens.len() {
            let cur = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(cur)
        } else {
            None
        }
    }

    fn bump_kind(&mut self) -> Option<Token> {
        self.bump().map(|c| c.kind)
    }

    fn eat(&mut self, expected: &Token) -> Result<(), ParserError> {
        let got = self.bump().ok_or_else(|| {
            let (line, column) = self.here();
            UnexpectedEof {
                file: self.file.clone(),
                line,
                column,
            }
        })?;
        if &got.kind == expected {
            Ok(())
        } else {
            Err(UnexpectedToken {
                expected: format_token(expected),
                found: format_token(&got.kind),
                file: self.file.clone(),
                line: got.line,
                column: got.column,
            })
        }
    }

    fn eat_if(&mut self, f: impl FnOnce(&Token) -> bool) -> Option<Token> {
        if let Some(cur) = self.peek()
            && f(&cur.kind)
        {
            return self.bump_kind();
        }

        None
    }

    fn expect_ident(&mut self, what: &'static str) -> Result<String, ParserError> {
        match self.bump() {
            Some(cur) => match cur.kind {
                Token::Ident(s) => Ok(s),
                other => Err(UnexpectedToken {
                    file: self.file.clone(),
                    expected: "identifier".into(),
                    found: format_token(&other),
                    line: cur.line,
                    column: cur.column,
                }),
            },
            None => {
                let (line, column) = self.here();
                Err(ExpectedIdent {
                    file: self.file.clone(),
                    what,
                    line,
                    column,
                })
            }
        }
    }

    fn parse_program(&mut self) -> Result<SessionTerm, ParserError> {
        let parsed = self.parse_session_term()?;
        if let Some(cur) = self.peek() {
            return Err(TrailingInput {
                file: self.file.clone(),
                found: format_token(&cur.kind),
                line: cur.line,
                column: cur.column,
            });
        }
        Ok(parsed)
    }

    fn parse_session_term(&mut self) -> Result<SessionTerm, ParserError> {
        self.parse_parallel()
    }

    fn parse_parallel(&mut self) -> Result<SessionTerm, ParserError> {
        let mut left = self.parse_repl()?;
        while matches!(self.peek_kind(), Some(Token::PipePipe)) {
            self.bump_kind();
            let right = self.parse_repl()?;
            left = SessionTerm::Parallel(Box::new(left), Box::new(right));
        }

        Ok(left)
    }

    fn parse_repl(&mut self) -> Result<SessionTerm, ParserError> {
        if matches!(self.peek_kind(), Some(Token::Bang)) {
            self.bump_kind();
            let body = self.parse_repl()?;
            return Ok(SessionTerm::Replicate(Box::new(body)));
        }
        self.parse_session_primary()
    }

    fn parse_session_primary(&mut self) -> Result<SessionTerm, ParserError> {
        use CmlTerm::*;
        use SessionTerm::*;
        use Token::*;
        use Value::*;
        match self.peek_kind() {
            Some(NewKw) => {
                self.bump_kind();
                let chan_name = self.expect_ident("channel binding")?;
                self.eat(&Colon)?;
                let session_type = self.parse_action()?;
                self.eat(&Dot)?;
                let body = self.parse_session_term()?;
                Ok(NewChannel(chan_name, Some(session_type), Box::new(body)))
            }

            Some(SendKw) => {
                self.bump_kind();
                let chan_name = self.parse_cml_term()?;
                if self.eat_if(|t| matches!(t, Comma)).is_none() {
                    let cur = self.peek().unwrap();
                    return Err(ExpectedComma {
                        file: self.file.clone(),
                        line: cur.line,
                        column: cur.column,
                    });
                }
                let value = self.parse_cml_term()?;

                let cont = if self.eat_if(|t| matches!(t, Semi)).is_some() {
                    self.parse_session_term()?
                } else {
                    End
                };
                Ok(Send(chan_name, value, Box::new(cont)))
            }

            Some(RecvKw) => {
                self.bump_kind();
                let chan_name = self.parse_cml_term()?;
                if self.eat_if(|t| matches!(t, Comma)).is_none() {
                    let cur = self.peek().unwrap();
                    return Err(ExpectedComma {
                        file: self.file.clone(),
                        line: cur.line,
                        column: cur.column,
                    });
                }
                let var_name = self.expect_ident("received variable")?;
                let cont = if self.eat_if(|t| matches!(t, Semi)).is_some() {
                    self.parse_session_term()?
                } else {
                    End
                };
                Ok(Receive(chan_name, var_name, Box::new(cont)))
            }

            Some(SelectKw) => {
                self.bump_kind();
                let chan_name = self.parse_cml_term()?;
                if self.eat_if(|t| matches!(t, Comma)).is_none() {
                    let cur = self.peek().unwrap();
                    return Err(ExpectedComma {
                        file: self.file.clone(),
                        line: cur.line,
                        column: cur.column,
                    });
                }
                let lbl = self.expect_ident("label")?;
                let lbl_term = Val(Label(lbl));
                let cont = if self.eat_if(|t| matches!(t, Semi)).is_some() {
                    self.parse_session_term()?
                } else {
                    End
                };
                Ok(Select(chan_name, lbl_term, Box::new(cont)))
            }

            Some(OfferKw) => {
                self.bump_kind();
                let chan_name = self.parse_cml_term()?;
                self.eat(&LBrace)?;
                let mut arms: Vec<(CmlTerm, Box<SessionTerm>)> = Vec::new();
                loop {
                    let lbl = self.expect_ident("label")?;
                    self.eat(&FatArrow)?;
                    let body = self.parse_session_term()?;
                    arms.push((Val(Label(lbl)), Box::new(body)));
                    if self.eat_if(|t| matches!(t, Pipe)).is_some() {
                        continue;
                    }
                    break;
                }

                self.eat(&RBrace)?;
                if arms.is_empty() {
                    return Err(EmptyBranchSet {
                        file: self.file.clone(),
                        line: self.tokens.last().map_or(1, |c| c.line),
                        column: self.tokens.last().map_or(1, |c| c.column + 1),
                    });
                }

                Ok(Offer(chan_name, arms))
            }

            Some(RecKw) => {
                self.bump_kind();
                let var = self.expect_ident("recursion variable")?;
                self.eat(&Dot)?;
                let body = self.parse_session_term()?;
                Ok(Rec(var, Box::new(body)))
            }

            Some(Ident(_)) => {
                let x = if let Some(Ident(str)) = self.bump_kind() {
                    str
                } else {
                    unreachable!()
                };
                Ok(SVar(x))
            }

            Some(LinkKw) => {
                self.bump_kind();
                self.eat(&LParen)?;
                let chan1 = self.parse_cml_term()?;
                if self.eat_if(|t| matches!(t, Comma)).is_none() {
                    let cur = self.peek().unwrap();
                    return Err(ExpectedComma {
                        file: self.file.clone(),
                        line: cur.line,
                        column: cur.column,
                    });
                }
                let chan2 = self.parse_cml_term()?;
                self.eat(&RParen)?;
                let cont = if self.eat_if(|t| matches!(t, Semi)).is_some() {
                    self.parse_session_term()?
                } else {
                    End
                };
                Ok(Link(chan1, chan2, Box::new(cont)))
            }

            Some(EndKw) => {
                self.bump_kind();
                Ok(End)
            }

            Some(LParen) => {
                self.bump_kind();
                let inner = self.parse_session_term()?;
                self.eat(&RParen)?;
                Ok(inner)
            }

            Some(tok) => {
                let cur = self.peek().unwrap();
                Err(UnexpectedToken {
                    file: self.file.clone(),
                    expected: "session term".into(),
                    found: format_token(tok),
                    line: cur.line,
                    column: cur.column,
                })
            }

            None => {
                let (line, column) = self.here();
                Err(UnexpectedEof {
                    file: self.file.clone(),
                    line,
                    column,
                })
            }
        }
    }

    fn parse_cml_term(&mut self) -> Result<CmlTerm, ParserError> {
        self.parse_cml_if()
    }

    fn parse_cml_if(&mut self) -> Result<CmlTerm, ParserError> {
        if matches!(self.peek_kind(), Some(Token::IfKw)) {
            self.bump_kind();
            let cond = self.parse_cml_term()?;
            self.eat(&Token::ThenKw)?;
            let then_branch = self.parse_cml_term()?;
            self.eat(&Token::ElseKw)?;
            let else_branch = self.parse_cml_term()?;
            Ok(CmlTerm::If(
                Box::new(cond),
                Box::new(then_branch),
                Box::new(else_branch),
            ))
        } else {
            self.parse_cml_equal()
        }
    }

    fn parse_cml_equal(&mut self) -> Result<CmlTerm, ParserError> {
        let mut left = self.parse_cml_add()?;
        while matches!(self.peek_kind(), Some(Token::EqEq)) {
            self.bump_kind();
            let right = self.parse_cml_add()?;
            left = CmlTerm::Equal(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_cml_add(&mut self) -> Result<CmlTerm, ParserError> {
        let mut left = self.parse_cml_app_or_annotation()?;
        while matches!(self.peek_kind(), Some(Token::Plus)) {
            self.bump_kind();
            let right = self.parse_cml_app_or_annotation()?;
            left = CmlTerm::Add(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_cml_app_or_annotation(&mut self) -> Result<CmlTerm, ParserError> {
        use Token::*;
        let mut tok = self.parse_cml_atom()?;
        if matches!(self.peek_kind(), Some(Colon)) {
            self.bump_kind();
            let ty = self.parse_type()?;
            return Ok(CmlTerm::Annot(Box::new(tok), ty));
        }

        loop {
            match self.peek_kind() {
                Some(RParen | RBrace | Semi | Comma | ThenKw | ElseKw | FatArrow | Colon) | None => {
                    break;
                }

                Some(EqEq | Plus) => break,

                Some(
                    SendKw | RecvKw | SelectKw | OfferKw | NewKw | RecKw | LinkKw | EndKw | Bang
                    | Amp | Oplus,
                ) => break,

                _ => {}
            }

            let save = self.pos;
            if let Ok(arg) = self.parse_cml_atom() {
                tok = CmlTerm::App(Box::new(tok), Box::new(arg));
            } else {
                self.pos = save;
                break;
            }
        }

        Ok(tok)
    }

    fn parse_cml_atom(&mut self) -> Result<CmlTerm, ParserError> {
        use CmlTerm::*;
        use Token::*;
        use Value::*;
        match self.peek_kind() {
            Some(FunKw) => {
                self.bump_kind();
                let name = self.expect_ident("function name")?;
                self.eat(&LParen)?;
                let param = self.expect_ident("function parameter")?;
                self.eat(&Colon)?;
                let param_ty = self.parse_type()?;
                self.eat(&RParen)?;
                self.eat(&ThinArrow)?;
                let ret_ty = self.parse_type()?;
                self.eat(&LBrace)?;
                let body = self.parse_cml_term()?;
                self.eat(&RBrace)?;

                let fun_val = Val(Lambda {
                    name: Some(name),
                    param,
                    param_type: Some(param_ty.clone()),
                    body: Box::new(body)
                });

                Ok(Annot(Box::new(fun_val), Type::Function(Box::new(param_ty), Box::new(ret_ty))))
            }

            Some(FixKw) => {
                self.bump_kind();
                self.eat(&LParen)?;
                let func = self.expect_ident("fix binder")?;
                self.eat(&Colon)?;
                let dom_ty = self.parse_type()?;
                self.eat(&ThinArrow)?;
                let cod_ty = self.parse_type()?;
                self.eat(&RParen)?;
                self.eat(&FatArrow)?;
                let body = self.parse_cml_term()?;
                Ok(Fix(func, Some((dom_ty, cod_ty)), Box::new(body)))
            }

            Some(RefKw) => {
                self.bump_kind();
                let expr = self.parse_cml_term()?;
                Ok(Ref(Box::new(expr)))
            }

            Some(GetKw) => {
                self.bump_kind();
                let expr = self.parse_cml_term()?;
                Ok(Get(Box::new(expr)))
            }

            Some(SetKw) => {
                self.bump_kind();
                let expr1 = self.parse_cml_term()?;
                if self.eat_if(|t| matches!(t, Eq)).is_none() {
                    let cur = self.peek().unwrap();
                    return Err(ExpectedEqual {
                        file: self.file.clone(),
                        line: cur.line,
                        column: cur.column,
                    });
                }
                let expr2 = self.parse_cml_term()?;
                Ok(Set(Box::new(expr1), Box::new(expr2)))
            }

            Some(TrueKw) => {
                self.bump_kind();
                Ok(Val(Bool(true)))
            }

            Some(FalseKw) => {
                self.bump_kind();
                Ok(Val(Bool(false)))
            }

            Some(UnitTy) => {
                self.bump_kind();
                Ok(Val(Unit))
            }

            Some(IntKw(_)) => {
                let n = if let Some(IntKw(i)) = self.bump_kind() {
                    i
                } else {
                    unreachable!()
                };
                Ok(Val(Int(n)))
            }

            Some(Ident(_)) => {
                let x = if let Some(Ident(str)) = self.bump_kind() {
                    str
                } else {
                    unreachable!()
                };
                Ok(Val(Var(x)))
            }

            Some(LParen) => {
                self.bump_kind();
                let inner = self.parse_cml_term()?;
                self.eat(&RParen)?;
                Ok(inner)
            }

            Some(tok) => {
                let cur = self.peek().unwrap();
                Err(UnexpectedToken {
                    file: self.file.clone(),
                    expected: "CML term".into(),
                    found: format_token(tok),
                    line: cur.line,
                    column: cur.column,
                })
            }

            None => {
                let (line, column) = self.here();
                Err(UnexpectedEof {
                    file: self.file.clone(),
                    line,
                    column,
                })
            }
        }
    }

    fn parse_type(&mut self) -> Result<Type, ParserError> {
        self.parse_type_arrow()
    }

    fn parse_type_arrow(&mut self) -> Result<Type, ParserError> {
        let lhs = self.parse_type_atom()?;
        if matches!(self.peek_kind(), Some(Token::FatArrow)) {
            self.bump_kind();
            let rhs = self.parse_type_atom()?;
            Ok(Type::Function(Box::new(lhs), Box::new(rhs)))
        } else {
            Ok(lhs)
        }
    }

    fn parse_type_atom(&mut self) -> Result<Type, ParserError> {
        use Token::*;
        use Type::*;
        match self.peek_kind() {
            Some(UnitTy) => {
                self.bump_kind();
                Ok(Unit)
            }

            Some(IntTy) => {
                self.bump_kind();
                Ok(Int)
            }

            Some(BoolTy) => {
                self.bump_kind();
                Ok(Bool)
            }

            Some(ChannelTy) => {
                self.bump_kind();
                let session_ty = self.parse_action()?;
                Ok(Channel(Box::new(Type::Session(Box::new(session_ty)))))
            }

            Some(LParen) => {
                self.bump_kind();
                let inner = self.parse_type()?;
                self.eat(&RParen)?;
                Ok(inner)
            }

            Some(tok) => {
                let cur = self.peek().unwrap();
                Err(UnexpectedToken {
                    file: self.file.clone(),
                    expected: "type".into(),
                    found: format_token(tok),
                    line: cur.line,
                    column: cur.column,
                })
            }

            None => {
                let (line, column) = self.here();
                Err(UnexpectedEof {
                    file: self.file.clone(),
                    line,
                    column,
                })
            }
        }
    }

    fn parse_action(&mut self) -> Result<SessionAction, ParserError> {
        use SessionAction::*;
        use Token::*;
        match self.peek_kind() {
            Some(EndKw) => {
                self.bump_kind();
                Ok(End)
            }

            Some(SendKw) => {
                self.bump_kind();
                if self.eat_if(|t| matches!(t, Lt)).is_none() {
                    let cur = self.peek().unwrap();
                    return Err(ExpectedCommType {
                        file: self.file.clone(),
                        line: cur.line,
                        column: cur.column,
                    });
                }
                let ty = self.parse_type()?;
                self.eat(&Gt)?;
                self.eat(&Semi)?;
                let cont = self.parse_action()?;
                Ok(SendAction(ty, Box::new(cont)))
            }

            Some(RecvKw) => {
                self.bump_kind();
                if self.eat_if(|t| matches!(t, Lt)).is_none() {
                    let cur = self.peek().unwrap();
                    return Err(ExpectedCommType {
                        file: self.file.clone(),
                        line: cur.line,
                        column: cur.column,
                    });
                }
                let ty = self.parse_type()?;
                self.eat(&Gt)?;
                self.eat(&Semi)?;
                let cont = self.parse_action()?;
                Ok(ReceiveAction(ty, Box::new(cont)))
            }

            Some(SelectKw) | Some(Oplus) => {
                self.bump_kind();
                self.eat(&LBrace)?;
                let mut arms: Vec<(String, SessionAction)> = Vec::new();
                loop {
                    let lbl = self.expect_ident("label")?;
                    self.eat(&Colon)?;
                    let body = self.parse_action()?;
                    if arms.iter().any(|(k, _)| k == &lbl) {
                        return Err(DuplicateLabel {
                            file: self.file.clone(),
                            label: lbl,
                            line: self.tokens.last().map_or(1, |c| c.line),
                            column: self.tokens.last().map_or(1, |c| c.column + 1),
                        });
                    }
                    arms.push((lbl, body));
                    if self.eat_if(|t| matches!(t, Pipe)).is_some() {
                        continue;
                    }
                    break;
                }
                self.eat(&RBrace)?;
                if arms.is_empty() {
                    return Err(EmptyBranchSet {
                        file: self.file.clone(),
                        line: self.tokens.last().map_or(1, |c| c.line),
                        column: self.tokens.last().map_or(1, |c| c.column + 1),
                    });
                }
                Ok(SelectAction(arms))
            }

            Some(OfferKw) | Some(Amp) => {
                self.bump_kind();
                self.eat(&LBrace)?;
                let mut arms: Vec<(String, SessionAction)> = Vec::new();
                loop {
                    let lbl = self.expect_ident("label")?;
                    self.eat(&Colon)?;
                    let body = self.parse_action()?;
                    if arms.iter().any(|(k, _)| k == &lbl) {
                        let (line, column) = self.here();
                        return Err(DuplicateLabel {
                            file: self.file.clone(),
                            label: lbl,
                            line,
                            column,
                        });
                    }
                    arms.push((lbl, body));
                    if self.eat_if(|t| matches!(t, Pipe)).is_some() {
                        continue;
                    }
                    break;
                }

                self.eat(&RBrace)?;
                if arms.is_empty() {
                    let (line, column) = self.here();
                    return Err(EmptyBranchSet {
                        file: self.file.clone(),
                        line,
                        column,
                    });
                }
                Ok(BranchAction(arms))
            }

            Some(RecKw) => {
                self.bump_kind();
                let var = self.expect_ident("recursion variable")?;
                self.eat(&Dot)?;
                let body = self.parse_action()?;
                Ok(RecAction(var, Box::new(body)))
            }

            Some(Ident(_)) => {
                let var = if let Some(Ident(str)) = self.bump_kind() {
                    str
                } else {
                    unreachable!()
                };
                Ok(Var(var))
            }

            Some(LParen) => {
                self.bump_kind();
                let inner = self.parse_action()?;
                self.eat(&RParen)?;
                Ok(inner)
            }

            Some(tok) => {
                let cur = self.peek().unwrap();
                Err(UnexpectedToken {
                    file: self.file.clone(),
                    expected: "session type".into(),
                    found: format_token(tok),
                    line: cur.line,
                    column: cur.column,
                })
            }

            None => {
                let (line, column) = self.here();
                Err(UnexpectedEof {
                    file: self.file.clone(),
                    line,
                    column,
                })
            }
        }
    }
}

fn format_token(tok: &Token) -> String {
    use Token::*;
    match tok {
        LParen => "'('".into(),
        RParen => "')'".into(),
        LBrace => "'{'".into(),
        RBrace => "'}'".into(),
        Lt => "'<'".into(),
        Gt => "'>'".into(),
        Dot => "'.'".into(),
        Comma => "','".into(),
        Semi => "';'".into(),
        Pipe => "'|'".into(),
        PipePipe => "'||'".into(),
        Colon => "':'".into(),
        Plus => "'+'".into(),
        Eq => "'='".into(),
        EqEq => "'=='".into(),
        FatArrow => "'=>'".into(),
        ThinArrow => "'->'".into(),
        Bang => "'!'".into(),
        FunKw => "'fun'".into(),
        FixKw => "'fix'".into(),
        IfKw => "'if'".into(),
        ThenKw => "'then'".into(),
        ElseKw => "'else'".into(),
        RefKw => "'ref'".into(),
        GetKw => "'get'".into(),
        SetKw => "'set'".into(),
        NewKw => "'new'".into(),
        SendKw => "'send'".into(),
        RecvKw => "'recv'".into(),
        SelectKw => "'select'".into(),
        OfferKw => "'offer'".into(),
        LinkKw => "'link'".into(),
        EndKw => "'end'".into(),
        RecKw => "'rec'".into(),
        UnitTy => "'unit'".into(),
        IntTy => "'int'".into(),
        BoolTy => "'bool'".into(),
        ChannelTy => "'channel'".into(),
        TrueKw => "'true'".into(),
        FalseKw => "'false'".into(),
        Ident(_) => "identifier".into(),
        IntKw(_) => "integer".into(),
        Oplus => "'sel'".into(),
        Amp => "'&'".into(),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Cursor {
    kind: Token,
    line: usize,
    column: usize,
}

fn make(tok: Token, line: usize, column: usize) -> Cursor {
    Cursor {
        kind: tok,
        line,
        column,
    }
}

pub fn parse_program_in(file: &str, src: &str) -> Result<SessionTerm, ParserError> {
    let tokens = Lexer::new(src).tokenize(file)?;
    let mut parser = Parser::new_with_file(tokens, file);
    parser.parse_program()
}

pub fn parse_type_in(file: &str, src: &str) -> Result<Type, ParserError> {
    let tokens = Lexer::new(src).tokenize(file)?;
    let mut parser = Parser::new_with_file(tokens, file);
    parser.parse_type()
}

pub fn parse_program(src: &str) -> Result<SessionTerm, ParserError> {
    parse_program_in("<stdin>", src)
}

pub fn parse_type_src(src: &str) -> Result<Type, ParserError> {
    parse_type_in("<stdin>", src)
}

pub fn parse_program_file<P: AsRef<Path>>(path: P) -> Result<SessionTerm, ParserError> {
    let p = path.as_ref();
    let src = fs::read_to_string(p).map_err(|e| ParserError::IoError {
        file: p.to_string_lossy().into_owned(),
        msg: e.to_string(),
    })?;
    parse_program_in(&p.to_string_lossy(), &src)
}

pub fn parse_type_file<P: AsRef<Path>>(path: P) -> Result<Type, ParserError> {
    let p = path.as_ref();
    let src = fs::read_to_string(p).map_err(|e| ParserError::IoError {
        file: p.to_string_lossy().into_owned(),
        msg: e.to_string(),
    })?;
    parse_type_in(&p.to_string_lossy(), &src)
}
