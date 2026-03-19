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
    tokens: Vec<Token>,
    next_idx: usize,
}

impl TokenStream {
    pub fn new() -> Self {
        Self {
            tokens: Vec::new(),
            next_idx: 0,
        }
    }

    pub fn next(&mut self) -> Option<&Token> {
        if self.next_idx < self.tokens.len() {
            self.next_idx += 1;
            Some(&self.tokens[self.next_idx - 1])
        } else {
            None
        }
    }

    pub fn peek(&self) -> Option<&Token> {
        if self.next_idx < self.tokens.len() {
            Some(&self.tokens[self.next_idx])
        } else {
            None
        }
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

    Ok(TokenStream { tokens, next_idx: 0 })
}

#[cfg(test)]
mod tests {
    use super::{lex, LexError, TokenKind};
    use crate::source::{File, FileId, Span};
    use std::path::PathBuf;

    fn test_file(text: &str) -> File {
        File {
            id: FileId(1),
            path: PathBuf::from("test.mars"),
            text: text.to_owned(),
        }
    }

    fn token_kinds(text: &str) -> Vec<TokenKind> {
        lex(&test_file(text))
            .unwrap()
            .tokens
            .into_iter()
            .map(|token| token.kind)
            .collect()
    }

    fn token_span_texts(text: &str) -> Vec<(TokenKind, Span, String)> {
        let file = test_file(text);
        let stream = lex(&file).unwrap();
        stream
            .tokens
            .into_iter()
            .map(|token| {
                let slice = file.text[token.span.start as usize..token.span.end as usize].to_owned();
                (token.kind, token.span, slice)
            })
            .collect()
    }

    #[test]
    fn lexes_commas_in_lists() {
        assert_eq!(
            token_kinds(r#"[ "a", "b" ]"#),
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
        assert_eq!(
            token_kinds("definition compact_hausdorff_space {}"),
            vec![
                TokenKind::Definition,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::RBrace,
            ]
        );
    }

    #[test]
    fn lexes_semver_as_single_token() {
        assert_eq!(
            token_kinds("version: 1.0.0;"),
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
    fn lexes_proof_signature_tokens() {
        assert_eq!(
            token_kinds("proof sample_theorem::basic_proof { kind: \"text\"; }"),
            vec![
                TokenKind::Proof,
                TokenKind::Ident,
                TokenKind::DoubleColon,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::Kind,
                TokenKind::Colon,
                TokenKind::SingleLineString,
                TokenKind::Semicolon,
                TokenKind::RBrace,
            ]
        );
    }

    #[test]
    fn lexes_all_current_keywords() {
        assert_eq!(
            token_kinds(
                "macro definition theorem name names version id proof proof_ref proofs content text label kind"
            ),
            vec![
                TokenKind::Macro,
                TokenKind::Definition,
                TokenKind::Theorem,
                TokenKind::Name,
                TokenKind::Names,
                TokenKind::Version,
                TokenKind::Id,
                TokenKind::Proof,
                TokenKind::ProofRef,
                TokenKind::Proofs,
                TokenKind::Content,
                TokenKind::Text,
                TokenKind::Label,
                TokenKind::Kind,
            ]
        );
    }

    #[test]
    fn lexes_identifiers_with_underscores_and_digits() {
        assert_eq!(
            token_kinds("_internal_name basic_proof theorem_2"),
            vec![TokenKind::Ident, TokenKind::Ident, TokenKind::Ident]
        );
    }

    #[test]
    fn single_line_string_allows_escaped_quote_and_backslash() {
        let spans = token_span_texts(r#""quote: \" and slash: \\""#);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].0, TokenKind::SingleLineString);
        assert_eq!(spans[0].2, r#""quote: \" and slash: \\""#);
    }

    #[test]
    fn multiline_string_accepts_crlf_after_opening_delimiter() {
        assert_eq!(
            token_kinds("\"\"\"\r\n    hello\r\n    \"\"\""),
            vec![TokenKind::MultiLineString]
        );
    }

    #[test]
    fn string_token_span_includes_delimiters() {
        let spans = token_span_texts("\"hello\"");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].0, TokenKind::SingleLineString);
        assert_eq!(spans[0].2, "\"hello\"");
    }

    #[test]
    fn multiline_string_token_span_includes_delimiters() {
        let text = "\"\"\"\n    hello\n    \"\"\"";
        let spans = token_span_texts(text);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].0, TokenKind::MultiLineString);
        assert_eq!(spans[0].2, text);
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

    #[test]
    fn rejects_unterminated_single_line_string() {
        let file = test_file("\"unterminated");
        assert!(matches!(lex(&file), Err(LexError::UnterminatedString(_))));
    }

    #[test]
    fn rejects_unterminated_multiline_string() {
        let file = test_file("\"\"\"\n    unterminated");
        assert!(matches!(lex(&file), Err(LexError::UnterminatedString(_))));
    }
}
