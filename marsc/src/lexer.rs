use crate::source::{File, FileId, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Punctuation
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Colon,
    DoubleColon,
    Semicolon,
    // Keywords
    Macro,
    Theorem,
    Name,
    Names,
    Version,
    Id,
    Proof,
    ProofRef,
    Proofs,
    Content,
    Text,
    Label,
    Kind,
    // Variable
    SingleLineString,
    MultiLineString,
    Ident,
    Semver,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    fn new(kind: TokenKind, file_id: FileId, start: u32, len: u32) -> Self {
        Token {
            kind,
            span: Span {
                file: file_id,
                start,
                end: start + len,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenStream {
    pub tokens: Vec<Token>,
}

impl TokenStream {
    pub fn new() -> Self {
        Self { tokens: Vec::new() }
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_keyword(s: &str) -> Option<TokenKind> {
    match s {
        "macro" => Some(TokenKind::Macro),
        "theorem" => Some(TokenKind::Theorem),
        "name" => Some(TokenKind::Name),
        "names" => Some(TokenKind::Names),
        "version" => Some(TokenKind::Version),
        "id" => Some(TokenKind::Id),
        "proof" => Some(TokenKind::Proof),
        "proof_ref" => Some(TokenKind::ProofRef),
        "proofs" => Some(TokenKind::Proofs),
        "content" => Some(TokenKind::Content),
        "text" => Some(TokenKind::Text),
        "label" => Some(TokenKind::Label),
        "kind" => Some(TokenKind::Kind),
        _ => None,
    }
}

#[derive(Debug)]
pub enum LexError {
    UnexpectedChar(char, Span),
    UnterminatedString(Span),
}

pub fn lex(file: &File) -> Result<TokenStream, LexError> {
    let mut tokens = Vec::<Token>::new();
    let mut char_indices = file.text.char_indices().peekable();

    while let Some((byte_offset, ch)) = char_indices.next() {
        if ch.is_ascii_whitespace() {
            continue;
        }

        let token = match ch {
            // Punctuation
            '[' => Token::new(TokenKind::LBracket, file.id, byte_offset as u32, 1),
            ']' => Token::new(TokenKind::RBracket, file.id, byte_offset as u32, 1),
            '{' => Token::new(TokenKind::LBrace, file.id, byte_offset as u32, 1),
            '}' => Token::new(TokenKind::RBrace, file.id, byte_offset as u32, 1),
            ':' => {
                if matches!(char_indices.peek(), Some((_, ':'))) {
                    _ = char_indices.next();
                    Token::new(TokenKind::DoubleColon, file.id, byte_offset as u32, 2)
                } else {
                    Token::new(TokenKind::Colon, file.id, byte_offset as u32, 1)
                }
            }
            ';' => Token::new(TokenKind::Semicolon, file.id, byte_offset as u32, 1),
            // Idents + keywords
            c if is_ident_start(c) => {
                let start = byte_offset;
                let end = loop {
                    if let Some((next_char_byte_offset, next_char)) = char_indices.peek() {
                        if is_ident_continue(*next_char) {
                            _ = char_indices.next();
                        } else {
                            break *next_char_byte_offset;
                        }
                    } else {
                        break file.text.len();
                    }
                };
                if let Some(keyword) = is_keyword(file.text.get(start..end).unwrap()) {
                    Token::new(keyword, file.id, byte_offset as u32, (end - start) as u32)
                } else {
                    Token::new(TokenKind::Ident, file.id, byte_offset as u32, (end - start) as u32)
                }
            }
            // Strings
            '"' => {
                let multiline_string = matches!(
                    file.text.get(byte_offset..byte_offset + 3),
                    Some("\"\"\""));
                let str_start_byte_offset: usize = if multiline_string {
                    _ = char_indices.next();
                    _ = char_indices.next();
                    byte_offset + 3
                } else {
                    byte_offset + 1
                };
                let mut escape_active = false;
                let str_end_byte_offset = loop {
                    let next = char_indices.peek().copied();
                    match next {
                        Some((_, '\\')) => {
                            _ = char_indices.next();
                            escape_active = true;
                        }
                        Some((next_char_byte_offset, '"')) if !escape_active => {
                            if !multiline_string {
                                _ = char_indices.next();
                                break next_char_byte_offset;
                            } else if matches!(
                                file.text.get(next_char_byte_offset..(next_char_byte_offset + 3)),
                                Some("\"\"\"")
                            ) {
                                _ = char_indices.next();
                                _ = char_indices.next();
                                _ = char_indices.next();
                                break next_char_byte_offset + 3;
                            }
                        }
                        Some(_) => {
                            _ = char_indices.next();
                            escape_active = false;
                        }
                        _ => {
                            break str_start_byte_offset;
                        }
                    }
                };
                if str_start_byte_offset == str_end_byte_offset {
                    return Err(LexError::UnterminatedString(file.span(
                        str_start_byte_offset as u32,
                        str_end_byte_offset as u32,
                    )));
                } else {
                    Token::new(
                        if multiline_string {
                            TokenKind::MultiLineString
                        } else {
                            TokenKind::SingleLineString
                        },
                        file.id,
                        str_start_byte_offset as u32,
                        (str_end_byte_offset - str_start_byte_offset) as u32,
                    )
                }
            }
            // TODO: Semver
            _ => {
                return Err(LexError::UnexpectedChar(
                    ch,
                    file.span(byte_offset as u32, byte_offset as u32 + 1),
                ));
            }
        };

        tokens.push(token);
    }

    Ok(TokenStream { tokens })
}
