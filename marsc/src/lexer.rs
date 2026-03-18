use crate::source::{File, FileId, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Punctuation
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    DoubleColon,
    Semicolon,
    // Keywords
    Macro,
    Definition,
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
        "definition" => Some(TokenKind::Definition),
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
    InvalidSemver(Span),
}

fn consume_digits<I>(char_indices: &mut std::iter::Peekable<I>) -> usize
where
    I: Iterator<Item = (usize, char)>,
{
    let mut count = 0;
    while let Some((_, ch)) = char_indices.peek() {
        if ch.is_ascii_digit() {
            _ = char_indices.next();
            count += 1;
        } else {
            break;
        }
    }
    count
}

fn lex_semver<I>(
    file: &File,
    start: usize,
    char_indices: &mut std::iter::Peekable<I>,
) -> Result<Token, LexError>
where
    I: Iterator<Item = (usize, char)>,
{
    let mut components = 1;
    _ = consume_digits(char_indices);

    while components < 3 {
        match char_indices.peek().copied() {
            Some((_, '.')) => {
                _ = char_indices.next();
            }
            _ => {
                return Err(LexError::InvalidSemver(
                    file.span(start as u32, start as u32 + 1),
                ));
            }
        }

        if consume_digits(char_indices) == 0 {
            return Err(LexError::InvalidSemver(file.span(start as u32, start as u32 + 1)));
        }
        components += 1;
    }

    if matches!(char_indices.peek(), Some((_, '.'))) {
        return Err(LexError::InvalidSemver(file.span(start as u32, start as u32 + 1)));
    }

    if matches!(char_indices.peek(), Some((_, ch)) if ch.is_ascii_alphabetic() || *ch == '_') {
        return Err(LexError::InvalidSemver(file.span(start as u32, start as u32 + 1)));
    }

    let end = char_indices
        .peek()
        .map(|(offset, _)| *offset)
        .unwrap_or(file.text.len());
    Ok(Token::new(
        TokenKind::Semver,
        file.id,
        start as u32,
        (end - start) as u32,
    ))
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
            ',' => Token::new(TokenKind::Comma, file.id, byte_offset as u32, 1),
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
            c if c.is_ascii_digit() => lex_semver(file, byte_offset, &mut char_indices)?,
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

#[cfg(test)]
mod tests {
    use super::{lex, LexError, TokenKind};
    use crate::source::{File, FileId};
    use std::path::PathBuf;

    fn test_file(text: &str) -> File {
        File {
            id: FileId(1),
            path: PathBuf::from("test.mars"),
            text: text.to_owned(),
        }
    }

    #[test]
    fn lexes_commas_in_lists() {
        let file = test_file(r#"[ "a", "b" ]"#);
        let stream = lex(&file).unwrap();
        let kinds: Vec<_> = stream.tokens.into_iter().map(|token| token.kind).collect();
        assert_eq!(
            kinds,
            vec![
                TokenKind::LBracket,
                TokenKind::SingleLineString,
                TokenKind::Comma,
                TokenKind::SingleLineString,
                TokenKind::RBracket,
            ]
        );
    }

    #[test]
    fn lexes_definition_keyword() {
        let file = test_file("definition compact_hausdorff_space {}");
        let stream = lex(&file).unwrap();
        assert_eq!(stream.tokens[0].kind, TokenKind::Definition);
    }

    #[test]
    fn lexes_semver_as_single_token() {
        let file = test_file("version: 1.0.0;");
        let stream = lex(&file).unwrap();
        let kinds: Vec<_> = stream.tokens.into_iter().map(|token| token.kind).collect();
        assert_eq!(
            kinds,
            vec![TokenKind::Version, TokenKind::Colon, TokenKind::Semver, TokenKind::Semicolon]
        );
    }

    #[test]
    fn rejects_malformed_semver() {
        for text in ["1.0", "1.0.0.1", "1..0", "1.0.a", "1a"] {
            let file = test_file(text);
            assert!(matches!(lex(&file), Err(LexError::InvalidSemver(_))), "{text}");
        }
    }
}
