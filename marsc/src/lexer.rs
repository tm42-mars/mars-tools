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
    NewlineInSingleLineString(Span),
    InvalidMultilineStringStart(Span),
    InvalidMultilineStringClose(Span),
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

fn is_line_terminator(ch: char) -> bool {
    matches!(ch, '\n' | '\r')
}

fn lex_single_line_string<I>(
    file: &File,
    start: usize,
    char_indices: &mut std::iter::Peekable<I>,
) -> Result<Token, LexError>
where
    I: Iterator<Item = (usize, char)>,
{
    let mut escape_active = false;

    while let Some((byte_offset, ch)) = char_indices.next() {
        if escape_active {
            escape_active = false;
            continue;
        }

        match ch {
            '\\' => escape_active = true,
            '"' => {
                let end = byte_offset + 1;
                return Ok(Token::new(
                    TokenKind::SingleLineString,
                    file.id,
                    start as u32,
                    (end - start) as u32,
                ));
            }
            c if is_line_terminator(c) => {
                return Err(LexError::NewlineInSingleLineString(file.span(
                    start as u32,
                    byte_offset as u32 + 1,
                )));
            }
            _ => {}
        }
    }

    Err(LexError::UnterminatedString(
        file.span(start as u32, file.text.len() as u32),
    ))
}

fn lex_multi_line_string<I>(
    file: &File,
    start: usize,
    char_indices: &mut std::iter::Peekable<I>,
) -> Result<Token, LexError>
where
    I: Iterator<Item = (usize, char)>,
{
    match char_indices.next() {
        Some((_, '\n')) => {}
        Some((_, '\r')) => {
            if !matches!(char_indices.peek(), Some((_, '\n'))) {
                return Err(LexError::InvalidMultilineStringStart(file.span(
                    start as u32,
                    (start + 3) as u32,
                )));
            }
            _ = char_indices.next();
        }
        _ => {
            return Err(LexError::InvalidMultilineStringStart(file.span(
                start as u32,
                (start + 3) as u32,
            )));
        }
    }

    let mut line_start = start + 3;

    while let Some((byte_offset, ch)) = char_indices.next() {
        if ch == '\n' {
            line_start = byte_offset + 1;
            continue;
        }

        if ch == '\r' {
            line_start = if matches!(char_indices.peek(), Some((_, '\n'))) {
                let (next_offset, _) = char_indices.next().unwrap();
                next_offset + 1
            } else {
                byte_offset + 1
            };
            continue;
        }

        if ch == '"' && matches!(file.text.get(byte_offset..byte_offset + 3), Some("\"\"\"")) {
            let prefix = &file.text[line_start..byte_offset];
            if prefix.chars().all(|c| c.is_ascii_whitespace()) {
                _ = char_indices.next();
                _ = char_indices.next();
                let end = byte_offset + 3;
                return Ok(Token::new(
                    TokenKind::MultiLineString,
                    file.id,
                    start as u32,
                    (end - start) as u32,
                ));
            }

            return Err(LexError::InvalidMultilineStringClose(file.span(
                line_start as u32,
                (byte_offset + 3) as u32,
            )));
        }
    }

    Err(LexError::UnterminatedString(
        file.span(start as u32, file.text.len() as u32),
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
                if matches!(file.text.get(byte_offset..byte_offset + 3), Some("\"\"\"")) {
                    _ = char_indices.next();
                    _ = char_indices.next();
                    lex_multi_line_string(file, byte_offset, &mut char_indices)?
                } else {
                    lex_single_line_string(file, byte_offset, &mut char_indices)?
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

    #[test]
    fn rejects_newline_in_single_line_string() {
        let file = test_file("\"hello\nworld\"");
        assert!(matches!(
            lex(&file),
            Err(LexError::NewlineInSingleLineString(_))
        ));
    }

    #[test]
    fn lexes_valid_multiline_string() {
        let file = test_file("\"\"\"\n    hello\n    \"\"\"");
        let stream = lex(&file).unwrap();
        assert_eq!(stream.tokens[0].kind, TokenKind::MultiLineString);
    }

    #[test]
    fn rejects_multiline_string_without_immediate_line_terminator() {
        let file = test_file("\"\"\"not allowed\n\"\"\"");
        assert!(matches!(
            lex(&file),
            Err(LexError::InvalidMultilineStringStart(_))
        ));
    }

    #[test]
    fn rejects_multiline_string_with_closing_delimiter_not_on_own_line() {
        let file = test_file("\"\"\"\n    hello\"\"\"");
        assert!(matches!(
            lex(&file),
            Err(LexError::InvalidMultilineStringClose(_))
        ));
    }
}
