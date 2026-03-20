use crate::lexer::{Token, TokenKind, TokenStream};
use crate::source::{SourceManager, Span};

/// Representation of an identifier like `Foo::Bar::Baz`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct QualifiedName {
    parts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NameNode {
    text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RichTextReservedFormKind {
    Def,
    Thm,
    Macro,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RichTextComponent {
    Raw(String),
    ReservedForm {
        kind: RichTextReservedFormKind,
        identifier: String,
    }
}

/// Parsed MArS-style rich text, e.g. supporting LaTeX-style math and MArS special
/// forms.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RichText {
    components: Vec<RichTextComponent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ProofKind {
    Text(RichText),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProofNode {
    name: QualifiedName,
    kind: ProofKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DefinitionNode {
    name: String,
    names: Vec<NameNode>,
    version: Version,
    id: String,
    content: RichText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TheoremNode {
    name: String,
    names: Vec<NameNode>,
    version: Version,
    id: String,
    proofs: Vec<String>,
    content: RichText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseError {
    UnexpectedEof {
        expected_kind: TokenKind,
        context: Option<&'static str>,
    },
    UnexpectedToken {
        expected_kind: TokenKind,
        context: Option<&'static str>,
        found: TokenKind,
        span: Span,
    },
    InvalidStringTokenKind {
        found: TokenKind,
        span: Span,
    },
    InvalidRichText {
        message: &'static str,
    },
    MissingRequiredField {
        field: &'static str,
    },
    DuplicateField {
        field: &'static str,
    },
    InvalidFieldValue {
        field: &'static str,
        message: &'static str,
    },
}

fn expect_token_kind<'a>(
    token: Option<&'a Token>,
    expected_kind: TokenKind,
    context: Option<&'static str>,
) -> Result<&'a Token, ParseError> {
    match token {
        Some(token) if token.kind == expected_kind => Ok(token),
        Some(token) => Err(ParseError::UnexpectedToken {
            expected_kind,
            context,
            found: token.kind.clone(),
            span: token.span,
        }),
        None => Err(ParseError::UnexpectedEof {
            expected_kind,
            context,
        }),
    }
}

fn parse_qualified_name(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<QualifiedName, ParseError> {
    let mut parts = Vec::<String>::new();

    let first = expect_token_kind(
        token_stream.next(),
        TokenKind::Ident,
        Some("expected qualified name"),
    )?;
    parts.push(source_manager.slice(first.span).to_owned());

    while matches!(token_stream.peek(), Some(token) if token.kind == TokenKind::DoubleColon) {
        _ = token_stream.next();
        let part = expect_token_kind(
            token_stream.next(),
            TokenKind::Ident,
            Some("expected identifier after `::`"),
        )?;
        parts.push(source_manager.slice(part.span).to_owned());
    }

    Ok(QualifiedName { parts })
}

fn decode_simple_escapes(text: &str) -> String {
    let mut decoded = String::new();
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                Some('\\') => {
                    _ = chars.next();
                    decoded.push('\\');
                }
                Some('"') => {
                    _ = chars.next();
                    decoded.push('"');
                }
                Some(_) => {
                    decoded.push('\\');
                }
                None => decoded.push('\\'),
            }
        } else {
            decoded.push(ch);
        }
    }

    decoded
}

fn parse_string_literal(
    source_manager: &SourceManager,
    token: &Token,
) -> Result<String, ParseError> {
    let raw = source_manager.slice(token.span);

    match token.kind {
        TokenKind::SingleLineString => {
            let inner = &raw[1..raw.len() - 1];
            Ok(decode_simple_escapes(inner))
        }
        TokenKind::MultiLineString => {
            let after_open = &raw[3..];
            let content_start = if let Some(rest) = after_open.strip_prefix("\r\n") {
                rest
            } else {
                after_open
                    .strip_prefix('\n')
                    .expect("lexer guarantees multiline strings start with a line terminator")
            };

            let close_idx = content_start
                .rfind("\"\"\"")
                .expect("lexer guarantees multiline strings end with a closing delimiter");
            let body_with_close_indent = &content_start[..close_idx];
            let normalized = body_with_close_indent.replace("\r\n", "\n").replace('\r', "\n");
            let mut lines: Vec<&str> = normalized.split('\n').collect();
            if matches!(lines.last(), Some(line) if line.chars().all(|ch| ch.is_ascii_whitespace()))
            {
                lines.pop();
            }
            let indentation = lines
                .iter()
                .filter(|line| !line.chars().all(|ch| ch.is_ascii_whitespace()))
                .map(|line| line.chars().take_while(|ch| ch.is_ascii_whitespace()).count())
                .min()
                .unwrap_or(0);

            let mut result = Vec::with_capacity(lines.len());
            for line in lines {
                if line.chars().all(|ch| ch.is_ascii_whitespace()) {
                    result.push(String::new());
                    continue;
                }

                let byte_offset = line
                    .char_indices()
                    .nth(indentation)
                    .map(|(idx, _)| idx)
                    .unwrap_or(line.len());
                result.push(decode_simple_escapes(&line[byte_offset..]));
            }

            Ok(result.join("\n"))
        }
        _ => Err(ParseError::InvalidStringTokenKind {
            found: token.kind.clone(),
            span: token.span,
        }),
    }
}

fn flush_raw_component(components: &mut Vec<RichTextComponent>, current_raw: &mut String) {
    if !current_raw.is_empty() {
        components.push(RichTextComponent::Raw(std::mem::take(current_raw)));
    }
}

fn parse_reserved_form(text: &str) -> Result<Option<(RichTextReservedFormKind, String, usize)>, ParseError> {
    let (kind, prefix_len) = if text.starts_with("\\mars_def{") {
        (RichTextReservedFormKind::Def, "\\mars_def{".len())
    } else if text.starts_with("\\mars_thm{") {
        (RichTextReservedFormKind::Thm, "\\mars_thm{".len())
    } else if text.starts_with("\\mars_macro{") {
        (RichTextReservedFormKind::Macro, "\\mars_macro{".len())
    } else if text.starts_with("\\mars_") {
        return Err(ParseError::InvalidRichText {
            message: "unknown reserved rich text form",
        });
    } else {
        return Ok(None);
    };

    let mut depth = 1usize;
    let mut argument = String::new();

    for (offset, ch) in text[prefix_len..].char_indices() {
        match ch {
            '{' => {
                depth += 1;
                argument.push(ch);
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some((kind, argument, prefix_len + offset + ch.len_utf8())));
                }
                argument.push(ch);
            }
            _ => argument.push(ch),
        }
    }

    Err(ParseError::InvalidRichText {
        message: "unterminated reserved rich text form",
    })
}

fn parse_rich_text(text: &str) -> Result<RichText, ParseError> {
    let mut components = Vec::new();
    let mut current_raw = String::new();
    let mut offset = 0usize;

    while offset < text.len() {
        let rest = &text[offset..];

        if let Some((kind, identifier, consumed_len)) = parse_reserved_form(rest)? {
            flush_raw_component(&mut components, &mut current_raw);
            components.push(RichTextComponent::ReservedForm { kind, identifier });
            offset += consumed_len;
            continue;
        }

        let ch = rest.chars().next().unwrap();
        current_raw.push(ch);
        offset += ch.len_utf8();
    }

    flush_raw_component(&mut components, &mut current_raw);
    Ok(RichText { components })
}

/// Parses a single `field_name: value;` entry.
///
/// Returns `(field_kind, parsed_value)`, where:
/// - `field_kind` is the token kind of the field name keyword or identifier
/// - `parsed_value` is produced by `parse_value`, which receives `field_kind`
///   plus the live token stream positioned at the field value
fn parse_field_with<T, F>(
    token_stream: &mut TokenStream,
    mut parse_value: F,
) -> Result<(TokenKind, T), ParseError>
where
    F: FnMut(TokenKind, &mut TokenStream) -> Result<T, ParseError>,
{
    let field_token = token_stream.next().ok_or(ParseError::UnexpectedEof {
        expected_kind: TokenKind::Ident,
        context: Some("expected field name"),
    })?;
    let field_kind = field_token.kind.clone();

    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::Colon,
        Some("expected `:` after field name"),
    )?;

    let parsed_value = parse_value(field_kind.clone(), token_stream)?;

    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::Semicolon,
        Some("expected `;` after field value"),
    )?;

    Ok((field_kind, parsed_value))
}

fn parse_list<T, F>(
    token_stream: &mut TokenStream,
    mut parse_item: F,
) -> Result<Vec<T>, ParseError>
where
    F: FnMut(&mut TokenStream) -> Result<T, ParseError>,
{
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::LBracket,
        Some("expected `[` to start list"),
    )?;

    let mut items = Vec::new();

    loop {
        match token_stream.peek() {
            Some(token) if token.kind == TokenKind::RBracket => {
                _ = token_stream.next();
                break;
            }
            Some(_) => {}
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected_kind: TokenKind::RBracket,
                    context: Some("expected `]` to close list"),
                })
            }
        }

        items.push(parse_item(token_stream)?);

        match token_stream.peek() {
            Some(token) if token.kind == TokenKind::Comma => {
                _ = token_stream.next();
            }
            Some(token) if token.kind == TokenKind::RBracket => {}
            Some(token) => {
                return Err(ParseError::UnexpectedToken {
                    expected_kind: TokenKind::Comma,
                    context: Some("expected `,` or `]` after list item"),
                    found: token.kind.clone(),
                    span: token.span,
                })
            }
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected_kind: TokenKind::RBracket,
                    context: Some("expected `]` to close list"),
                })
            }
        }
    }

    Ok(items)
}

fn parse_string_value(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<String, ParseError> {
    let token = token_stream.next().ok_or(ParseError::UnexpectedEof {
        expected_kind: TokenKind::SingleLineString,
        context: Some("expected string value"),
    })?;
    parse_string_literal(source_manager, token)
}

fn parse_ident_value(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<String, ParseError> {
    let token = expect_token_kind(
        token_stream.next(),
        TokenKind::Ident,
        Some("expected identifier"),
    )?;
    Ok(source_manager.slice(token.span).to_owned())
}

fn parse_proof_ref_value(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<String, ParseError> {
    match token_stream.peek() {
        Some(token) if token.kind == TokenKind::Ident => {
            let token = token_stream.next().unwrap();
            return Ok(source_manager.slice(token.span).to_owned());
        }
        Some(token) if token.kind == TokenKind::ProofRef => {}
        Some(token) => {
            return Err(ParseError::UnexpectedToken {
                expected_kind: TokenKind::ProofRef,
                context: Some("expected proof_ref object or identifier sugar"),
                found: token.kind.clone(),
                span: token.span,
            })
        }
        None => {
            return Err(ParseError::UnexpectedEof {
                expected_kind: TokenKind::ProofRef,
                context: Some("expected proof_ref object or identifier sugar"),
            })
        }
    }

    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::ProofRef,
        Some("expected `proof_ref`"),
    )?;
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::LBrace,
        Some("expected `{` after `proof_ref`"),
    )?;

    let mut label: Option<String> = None;

    loop {
        match token_stream.peek() {
            Some(token) if token.kind == TokenKind::RBrace => {
                _ = token_stream.next();
                break;
            }
            Some(_) => {}
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected_kind: TokenKind::RBrace,
                    context: Some("expected `}` to close proof_ref"),
                })
            }
        }

        let (field_kind, parsed_value) =
            parse_field_with(token_stream, |_, ts| parse_ident_value(source_manager, ts))?;
        match field_kind {
            TokenKind::Label => {
                if label.is_some() {
                    return Err(ParseError::DuplicateField { field: "label" });
                }
                label = Some(parsed_value);
            }
            _ => {}
        }
    }

    label.ok_or(ParseError::MissingRequiredField { field: "label" })
}

fn parse_version_value(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<Version, ParseError> {
    let token = expect_token_kind(
        token_stream.next(),
        TokenKind::Semver,
        Some("expected version literal"),
    )?;
    let text = source_manager.slice(token.span);
    let mut parts = text.split('.');

    let major = parts.next().unwrap().parse::<u32>().unwrap();
    let minor = parts.next().unwrap().parse::<u32>().unwrap();
    let patch = parts.next().unwrap().parse::<u32>().unwrap();

    Ok(Version { major, minor, patch })
}

fn parse_name(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<NameNode, ParseError> {
    match token_stream.peek() {
        Some(token)
            if matches!(
                token.kind,
                TokenKind::SingleLineString | TokenKind::MultiLineString
            ) =>
        {
            return Ok(NameNode {
                text: parse_string_value(source_manager, token_stream)?,
            });
        }
        Some(token) if token.kind == TokenKind::Name => {}
        Some(token) => {
            return Err(ParseError::UnexpectedToken {
                expected_kind: TokenKind::Name,
                context: Some("expected name object or string sugar"),
                found: token.kind.clone(),
                span: token.span,
            })
        }
        None => {
            return Err(ParseError::UnexpectedEof {
                expected_kind: TokenKind::Name,
                context: Some("expected name object or string sugar"),
            })
        }
    }

    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::Name,
        Some("expected `name`"),
    )?;
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::LBrace,
        Some("expected `{` after `name`"),
    )?;

    let mut text: Option<String> = None;

    loop {
        match token_stream.peek() {
            Some(token) if token.kind == TokenKind::RBrace => {
                _ = token_stream.next();
                break;
            }
            Some(_) => {}
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected_kind: TokenKind::RBrace,
                    context: Some("expected `}` to close name"),
                })
            }
        }

        let (field_kind, parsed_value) =
            parse_field_with(token_stream, |_, ts| parse_string_value(source_manager, ts))?;
        match field_kind {
            TokenKind::Text => {
                if text.is_some() {
                    return Err(ParseError::DuplicateField { field: "text" });
                }
                text = Some(parsed_value);
            }
            _ => {}
        }
    }

    Ok(NameNode {
        text: text.ok_or(ParseError::MissingRequiredField { field: "text" })?,
    })
}

fn parse_proof(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<ProofNode, ParseError> {
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::Proof,
        Some("expected proof declaration"),
    )?;
    let name = parse_qualified_name(source_manager, token_stream)?;
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::LBrace,
        None,
    )?;

    let mut parsed_kind: Option<ProofKind> = None;
    let mut parsed_content: Option<RichText> = None;

    loop {
        match token_stream.peek() {
            Some(token) if token.kind == TokenKind::RBrace => {
                _ = token_stream.next();
                break;
            }
            Some(_) => {}
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected_kind: TokenKind::RBrace,
                    context: Some("expected `}` to close proof"),
                })
            }
        }

        enum ProofFieldValue {
            Kind(String),
            Content(RichText),
            Ignored,
        }

        let (field_kind, parsed_value) = parse_field_with(token_stream, |field_kind, ts| {
            match field_kind {
                TokenKind::Kind => parse_string_value(source_manager, ts).map(ProofFieldValue::Kind),
                TokenKind::Content => parse_string_value(source_manager, ts)
                    .and_then(|text| parse_rich_text(&text))
                    .map(ProofFieldValue::Content),
                _ => {
                    let _ = ts.next().ok_or(ParseError::UnexpectedEof {
                        expected_kind: TokenKind::Ident,
                        context: Some("expected field value"),
                    })?;
                    Ok(ProofFieldValue::Ignored)
                }
            }
        })?;

        match (field_kind, parsed_value) {
            (TokenKind::Kind, ProofFieldValue::Kind(kind)) => {
                if parsed_kind.is_some() {
                    return Err(ParseError::DuplicateField { field: "kind" });
                }
                if kind != "text" {
                    return Err(ParseError::InvalidFieldValue {
                        field: "kind",
                        message: "proof kind must be \"text\"",
                    });
                }
                parsed_kind = Some(ProofKind::Text(RichText {
                    components: Vec::new(),
                }));
            }
            (TokenKind::Content, ProofFieldValue::Content(content)) => {
                if parsed_content.is_some() {
                    return Err(ParseError::DuplicateField { field: "content" });
                }
                parsed_content = Some(content);
            }
            _ => {}
        }
    }

    match (parsed_kind, parsed_content) {
        (Some(ProofKind::Text(_)), Some(content)) => Ok(ProofNode {
            name,
            kind: ProofKind::Text(content),
        }),
        (None, _) => Err(ParseError::MissingRequiredField { field: "kind" }),
        (_, None) => Err(ParseError::MissingRequiredField { field: "content" }),
    }
}

fn parse_definition(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<DefinitionNode, ParseError> {
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::Definition,
        Some("expected definition declaration"),
    )?;
    let name = parse_ident_value(source_manager, token_stream)?;
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::LBrace,
        Some("expected `{` after definition identifier"),
    )?;

    let mut names: Option<Vec<NameNode>> = None;
    let mut version: Option<Version> = None;
    let mut id: Option<String> = None;
    let mut content: Option<RichText> = None;

    loop {
        match token_stream.peek() {
            Some(token) if token.kind == TokenKind::RBrace => {
                _ = token_stream.next();
                break;
            }
            Some(_) => {}
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected_kind: TokenKind::RBrace,
                    context: Some("expected `}` to close definition"),
                })
            }
        }

        enum DefinitionFieldValue {
            Names(Vec<NameNode>),
            Version(Version),
            Id(String),
            Content(RichText),
            Ignored,
        }

        let (field_kind, parsed_value) = parse_field_with(token_stream, |field_kind, ts| {
            match field_kind {
                TokenKind::Names => parse_list(ts, |ts| parse_name(source_manager, ts))
                    .map(DefinitionFieldValue::Names),
                TokenKind::Version => parse_version_value(source_manager, ts)
                    .map(DefinitionFieldValue::Version),
                TokenKind::Id => parse_string_value(source_manager, ts).map(DefinitionFieldValue::Id),
                TokenKind::Content => parse_string_value(source_manager, ts)
                    .and_then(|text| parse_rich_text(&text))
                    .map(DefinitionFieldValue::Content),
                _ => {
                    let _ = ts.next().ok_or(ParseError::UnexpectedEof {
                        expected_kind: TokenKind::Ident,
                        context: Some("expected field value"),
                    })?;
                    Ok(DefinitionFieldValue::Ignored)
                }
            }
        })?;

        match (field_kind, parsed_value) {
            (TokenKind::Names, DefinitionFieldValue::Names(parsed_names)) => {
                if names.is_some() {
                    return Err(ParseError::DuplicateField { field: "names" });
                }
                if parsed_names.is_empty() {
                    return Err(ParseError::InvalidFieldValue {
                        field: "names",
                        message: "definition names list must not be empty",
                    });
                }
                names = Some(parsed_names);
            }
            (TokenKind::Version, DefinitionFieldValue::Version(parsed_version)) => {
                if version.is_some() {
                    return Err(ParseError::DuplicateField { field: "version" });
                }
                version = Some(parsed_version);
            }
            (TokenKind::Id, DefinitionFieldValue::Id(parsed_id)) => {
                if id.is_some() {
                    return Err(ParseError::DuplicateField { field: "id" });
                }
                id = Some(parsed_id);
            }
            (TokenKind::Content, DefinitionFieldValue::Content(parsed_content)) => {
                if content.is_some() {
                    return Err(ParseError::DuplicateField { field: "content" });
                }
                content = Some(parsed_content);
            }
            _ => {}
        }
    }

    Ok(DefinitionNode {
        name,
        names: names.ok_or(ParseError::MissingRequiredField { field: "names" })?,
        version: version.ok_or(ParseError::MissingRequiredField { field: "version" })?,
        id: id.ok_or(ParseError::MissingRequiredField { field: "id" })?,
        content: content.ok_or(ParseError::MissingRequiredField { field: "content" })?,
    })
}

fn parse_theorem(
    source_manager: &SourceManager,
    token_stream: &mut TokenStream,
) -> Result<TheoremNode, ParseError> {
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::Theorem,
        Some("expected theorem declaration"),
    )?;
    let name = parse_ident_value(source_manager, token_stream)?;
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::LBrace,
        Some("expected `{` after theorem identifier"),
    )?;

    let mut names: Option<Vec<NameNode>> = None;
    let mut version: Option<Version> = None;
    let mut id: Option<String> = None;
    let mut proofs: Option<Vec<String>> = None;
    let mut content: Option<RichText> = None;

    loop {
        match token_stream.peek() {
            Some(token) if token.kind == TokenKind::RBrace => {
                _ = token_stream.next();
                break;
            }
            Some(_) => {}
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected_kind: TokenKind::RBrace,
                    context: Some("expected `}` to close theorem"),
                })
            }
        }

        enum TheoremFieldValue {
            Names(Vec<NameNode>),
            Version(Version),
            Id(String),
            Proofs(Vec<String>),
            Content(RichText),
            Ignored,
        }

        let (field_kind, parsed_value) = parse_field_with(token_stream, |field_kind, ts| {
            match field_kind {
                TokenKind::Names => parse_list(ts, |ts| parse_name(source_manager, ts))
                    .map(TheoremFieldValue::Names),
                TokenKind::Version => parse_version_value(source_manager, ts)
                    .map(TheoremFieldValue::Version),
                TokenKind::Id => parse_string_value(source_manager, ts).map(TheoremFieldValue::Id),
                TokenKind::Proofs => parse_list(ts, |ts| parse_proof_ref_value(source_manager, ts))
                    .map(TheoremFieldValue::Proofs),
                TokenKind::Content => parse_string_value(source_manager, ts)
                    .and_then(|text| parse_rich_text(&text))
                    .map(TheoremFieldValue::Content),
                _ => {
                    let _ = ts.next().ok_or(ParseError::UnexpectedEof {
                        expected_kind: TokenKind::Ident,
                        context: Some("expected field value"),
                    })?;
                    Ok(TheoremFieldValue::Ignored)
                }
            }
        })?;

        match (field_kind, parsed_value) {
            (TokenKind::Names, TheoremFieldValue::Names(parsed_names)) => {
                if names.is_some() {
                    return Err(ParseError::DuplicateField { field: "names" });
                }
                names = Some(parsed_names);
            }
            (TokenKind::Version, TheoremFieldValue::Version(parsed_version)) => {
                if version.is_some() {
                    return Err(ParseError::DuplicateField { field: "version" });
                }
                version = Some(parsed_version);
            }
            (TokenKind::Id, TheoremFieldValue::Id(parsed_id)) => {
                if id.is_some() {
                    return Err(ParseError::DuplicateField { field: "id" });
                }
                id = Some(parsed_id);
            }
            (TokenKind::Proofs, TheoremFieldValue::Proofs(parsed_proofs)) => {
                if proofs.is_some() {
                    return Err(ParseError::DuplicateField { field: "proofs" });
                }
                if parsed_proofs.is_empty() {
                    return Err(ParseError::InvalidFieldValue {
                        field: "proofs",
                        message: "theorem proofs list must not be empty",
                    });
                }
                proofs = Some(parsed_proofs);
            }
            (TokenKind::Content, TheoremFieldValue::Content(parsed_content)) => {
                if content.is_some() {
                    return Err(ParseError::DuplicateField { field: "content" });
                }
                content = Some(parsed_content);
            }
            _ => {}
        }
    }

    Ok(TheoremNode {
        name,
        names: names.ok_or(ParseError::MissingRequiredField { field: "names" })?,
        version: version.ok_or(ParseError::MissingRequiredField { field: "version" })?,
        id: id.ok_or(ParseError::MissingRequiredField { field: "id" })?,
        proofs: proofs.ok_or(ParseError::MissingRequiredField { field: "proofs" })?,
        content: content.ok_or(ParseError::MissingRequiredField { field: "content" })?,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        parse_definition, parse_list, parse_name, parse_proof, parse_qualified_name,
        parse_rich_text, parse_string_value, parse_string_literal, parse_theorem,
        DefinitionNode, NameNode, ParseError, TheoremNode, Version,
        ProofKind, RichText, RichTextComponent, RichTextReservedFormKind,
    };
    use crate::lexer::{lex, TokenKind, TokenStream};
    use crate::source::SourceManager;
    use std::path::PathBuf;

    fn lex_test_input(text: &str) -> (SourceManager, TokenStream) {
        let mut source_manager = SourceManager::new();
        let file_id = source_manager.add_file(PathBuf::from("test.mars"), text.to_owned());
        let token_stream = {
            let file = source_manager.get(file_id);
            lex(file).unwrap()
        };
        (source_manager, token_stream)
    }

    fn lex_first_token(text: &str) -> (SourceManager, crate::lexer::Token) {
        let (source_manager, mut token_stream) = lex_test_input(text);
        let token = token_stream.next().unwrap().clone();
        (source_manager, token)
    }

    #[test]
    fn parse_qualified_name_parses_multiple_parts() {
        let (source_manager, mut token_stream) = lex_test_input("alpha::beta::gamma");

        let qualified_name = parse_qualified_name(&source_manager, &mut token_stream).unwrap();

        assert_eq!(qualified_name.parts, vec!["alpha", "beta", "gamma"]);
        assert!(token_stream.peek().is_none());
    }

    #[test]
    fn parse_string_literal_decodes_single_line_escapes() {
        let (source_manager, token) = lex_first_token(r#""quote: \" and slash: \\""#);

        let decoded = parse_string_literal(&source_manager, &token).unwrap();

        assert_eq!(decoded, "quote: \" and slash: \\");
    }

    #[test]
    fn parse_string_literal_deindents_multiline_content() {
        let (source_manager, token) =
            lex_first_token("\"\"\"\n    alpha\n      beta\n    \"\"\"");

        let decoded = parse_string_literal(&source_manager, &token).unwrap();

        assert_eq!(decoded, "alpha\n  beta");
    }

    #[test]
    fn parse_string_literal_ignores_blank_lines_for_multiline_indentation() {
        let (source_manager, token) =
            lex_first_token("\"\"\"\n\n        alpha\n\n        beta\n    \"\"\"");

        let decoded = parse_string_literal(&source_manager, &token).unwrap();

        assert_eq!(decoded, "\nalpha\n\nbeta");
    }

    #[test]
    fn parse_string_literal_handles_spec_style_multiline_example() {
        let (source_manager, token) = lex_first_token(
            "\"\"\"\n    Let \\(X\\) be a \\mars_def{metric_space}.\n    Let \\(Y\\subseteq X\\).\n\"\"\"",
        );

        let decoded = parse_string_literal(&source_manager, &token).unwrap();

        assert_eq!(
            decoded,
            "Let \\(X\\) be a \\mars_def{metric_space}.\nLet \\(Y\\subseteq X\\)."
        );
    }

    #[test]
    fn parse_list_parses_empty_string_list() {
        let (source_manager, mut token_stream) = lex_test_input("[]");

        let items = parse_list(&mut token_stream, |ts| parse_string_value(&source_manager, ts))
            .unwrap();

        assert!(items.is_empty());
        assert!(token_stream.peek().is_none());
    }

    #[test]
    fn parse_list_parses_multiple_string_items() {
        let (source_manager, mut token_stream) =
            lex_test_input(r#"["alpha", "beta", "gamma"]"#);

        let items = parse_list(&mut token_stream, |ts| parse_string_value(&source_manager, ts))
            .unwrap();

        assert_eq!(items, vec!["alpha", "beta", "gamma"]);
        assert!(token_stream.peek().is_none());
    }

    #[test]
    fn parse_list_rejects_missing_comma() {
        let (source_manager, mut token_stream) = lex_test_input(r#"["alpha" "beta"]"#);

        assert!(matches!(
            parse_list(&mut token_stream, |ts| parse_string_value(&source_manager, ts)),
            Err(ParseError::UnexpectedToken {
                expected_kind: TokenKind::Comma,
                context: Some("expected `,` or `]` after list item"),
                ..
            })
        ));
    }

    #[test]
    fn parse_name_accepts_string_sugar() {
        let (source_manager, mut token_stream) = lex_test_input(r#""compact Hausdorff space""#);

        let name = parse_name(&source_manager, &mut token_stream).unwrap();

        assert_eq!(
            name,
            NameNode {
                text: "compact Hausdorff space".to_owned(),
            }
        );
        assert!(token_stream.peek().is_none());
    }

    #[test]
    fn parse_name_accepts_explicit_name_object() {
        let (source_manager, mut token_stream) =
            lex_test_input(r#"name { text: "compact Hausdorff space"; }"#);

        let name = parse_name(&source_manager, &mut token_stream).unwrap();

        assert_eq!(
            name,
            NameNode {
                text: "compact Hausdorff space".to_owned(),
            }
        );
        assert!(token_stream.peek().is_none());
    }

    #[test]
    fn parse_name_ignores_unknown_future_fields() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"name { text: "compact Hausdorff space"; language: "en"; }"#,
        );

        let name = parse_name(&source_manager, &mut token_stream).unwrap();

        assert_eq!(
            name,
            NameNode {
                text: "compact Hausdorff space".to_owned(),
            }
        );
    }

    #[test]
    fn parse_name_rejects_missing_text_field() {
        let (source_manager, mut token_stream) = lex_test_input(r#"name { language: "en"; }"#);

        assert!(matches!(
            parse_name(&source_manager, &mut token_stream),
            Err(ParseError::MissingRequiredField { field: "text" })
        ));
    }

    #[test]
    fn parse_definition_accepts_names_in_both_forms() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"definition compact_hausdorff_space {
                names: [ "compact Hausdorff space", name { text: "CH space"; } ];
                version: 1.0.0;
                id: "def-compact-hausdorff-space";
                content: "A topological space that is compact and Hausdorff.";
            }"#,
        );

        let definition = parse_definition(&source_manager, &mut token_stream).unwrap();

        assert_eq!(
            definition,
            DefinitionNode {
                name: "compact_hausdorff_space".to_owned(),
                names: vec![
                    NameNode {
                        text: "compact Hausdorff space".to_owned(),
                    },
                    NameNode {
                        text: "CH space".to_owned(),
                    },
                ],
                version: Version {
                    major: 1,
                    minor: 0,
                    patch: 0,
                },
                id: "def-compact-hausdorff-space".to_owned(),
                content: RichText {
                    components: vec![RichTextComponent::Raw(
                        "A topological space that is compact and Hausdorff.".to_owned(),
                    )],
                },
            }
        );
    }

    #[test]
    fn parse_definition_ignores_unknown_future_fields() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"definition compact_hausdorff_space {
                names: [ name { text: "compact Hausdorff space"; language: "en"; } ];
                version: 1.0.0;
                id: "def-compact-hausdorff-space";
                provenance: "future-version-field";
                content: "A topological space that is compact and Hausdorff.";
            }"#,
        );

        let definition = parse_definition(&source_manager, &mut token_stream).unwrap();

        assert_eq!(definition.name, "compact_hausdorff_space");
        assert_eq!(definition.names.len(), 1);
    }

    #[test]
    fn parse_definition_rejects_missing_required_field() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"definition compact_hausdorff_space {
                names: [ "compact Hausdorff space" ];
                version: 1.0.0;
                content: "A topological space that is compact and Hausdorff.";
            }"#,
        );

        assert!(matches!(
            parse_definition(&source_manager, &mut token_stream),
            Err(ParseError::MissingRequiredField { field: "id" })
        ));
    }

    #[test]
    fn parse_definition_rejects_empty_names_list() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"definition compact_hausdorff_space {
                names: [];
                version: 1.0.0;
                id: "def-compact-hausdorff-space";
                content: "A topological space that is compact and Hausdorff.";
            }"#,
        );

        assert!(matches!(
            parse_definition(&source_manager, &mut token_stream),
            Err(ParseError::InvalidFieldValue {
                field: "names",
                message: "definition names list must not be empty",
            })
        ));
    }

    #[test]
    fn parse_theorem_accepts_empty_names_and_nonempty_proofs() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"theorem sample_theorem {
                names: [];
                version: 1.0.0;
                id: "thm-sample-theorem";
                proofs: [ basic_proof ];
                content: "A sample theorem.";
            }"#,
        );

        let theorem = parse_theorem(&source_manager, &mut token_stream).unwrap();

        assert_eq!(
            theorem,
            TheoremNode {
                name: "sample_theorem".to_owned(),
                names: vec![],
                version: Version {
                    major: 1,
                    minor: 0,
                    patch: 0,
                },
                id: "thm-sample-theorem".to_owned(),
                proofs: vec!["basic_proof".to_owned()],
                content: RichText {
                    components: vec![RichTextComponent::Raw("A sample theorem.".to_owned())],
                },
            }
        );
    }

    #[test]
    fn parse_theorem_ignores_unknown_future_fields() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"theorem sample_theorem {
                names: [];
                version: 1.0.0;
                id: "thm-sample-theorem";
                proofs: [ basic_proof ];
                provenance: "future-version-field";
                content: "A sample theorem.";
            }"#,
        );

        let theorem = parse_theorem(&source_manager, &mut token_stream).unwrap();

        assert_eq!(theorem.proofs, vec!["basic_proof"]);
    }

    #[test]
    fn parse_theorem_rejects_empty_proofs_list() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"theorem sample_theorem {
                names: [];
                version: 1.0.0;
                id: "thm-sample-theorem";
                proofs: [];
                content: "A sample theorem.";
            }"#,
        );

        assert!(matches!(
            parse_theorem(&source_manager, &mut token_stream),
            Err(ParseError::InvalidFieldValue {
                field: "proofs",
                message: "theorem proofs list must not be empty",
            })
        ));
    }

    #[test]
    fn parse_theorem_rejects_missing_required_field() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"theorem sample_theorem {
                names: [];
                version: 1.0.0;
                id: "thm-sample-theorem";
                content: "A sample theorem.";
            }"#,
        );

        assert!(matches!(
            parse_theorem(&source_manager, &mut token_stream),
            Err(ParseError::MissingRequiredField { field: "proofs" })
        ));
    }

    #[test]
    fn parse_theorem_accepts_explicit_proof_ref_form() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"theorem sample_theorem {
                names: [];
                version: 1.0.0;
                id: "thm-sample-theorem";
                proofs: [ proof_ref { label: basic_proof; } ];
                content: "A sample theorem.";
            }"#,
        );

        let theorem = parse_theorem(&source_manager, &mut token_stream).unwrap();

        assert_eq!(theorem.proofs, vec!["basic_proof"]);
    }

    #[test]
    fn parse_theorem_accepts_mixed_proof_ref_forms() {
        let (source_manager, mut token_stream) = lex_test_input(
            r#"theorem sample_theorem {
                names: [];
                version: 1.0.0;
                id: "thm-sample-theorem";
                proofs: [ basic_proof, proof_ref { label: alternate_proof; } ];
                content: "A sample theorem.";
            }"#,
        );

        let theorem = parse_theorem(&source_manager, &mut token_stream).unwrap();

        assert_eq!(theorem.proofs, vec!["basic_proof", "alternate_proof"]);
    }

    #[test]
    fn parse_rich_text_parses_known_reserved_forms() {
        let rich_text = parse_rich_text(
            "See \\mars_def{metric_space} and \\mars_thm{mean_value_theorem}.",
        )
        .unwrap();

        assert_eq!(
            rich_text,
            RichText {
                components: vec![
                    RichTextComponent::Raw("See ".to_owned()),
                    RichTextComponent::ReservedForm {
                        kind: RichTextReservedFormKind::Def,
                        identifier: "metric_space".to_owned(),
                    },
                    RichTextComponent::Raw(" and ".to_owned()),
                    RichTextComponent::ReservedForm {
                        kind: RichTextReservedFormKind::Thm,
                        identifier: "mean_value_theorem".to_owned(),
                    },
                    RichTextComponent::Raw(".".to_owned()),
                ],
            }
        );
    }

    #[test]
    fn parse_rich_text_preserves_non_mars_commands_as_raw_text() {
        let rich_text = parse_rich_text("Let \\(X\\) and \\alpha be given.").unwrap();

        assert_eq!(
            rich_text,
            RichText {
                components: vec![RichTextComponent::Raw(
                    "Let \\(X\\) and \\alpha be given.".to_owned()
                )],
            }
        );
    }

    #[test]
    fn parse_rich_text_rejects_unknown_mars_command() {
        assert!(matches!(
            parse_rich_text("\\mars_bad{foo}"),
            Err(ParseError::InvalidRichText {
                message: "unknown reserved rich text form",
            })
        ));
    }

    #[test]
    fn parse_rich_text_supports_balanced_braces_in_argument() {
        let rich_text = parse_rich_text("\\mars_def{foo_{bar}}").unwrap();

        assert_eq!(
            rich_text,
            RichText {
                components: vec![RichTextComponent::ReservedForm {
                    kind: RichTextReservedFormKind::Def,
                    identifier: "foo_{bar}".to_owned(),
                }],
            }
        );
    }

    #[test]
    fn parse_rich_text_rejects_unterminated_reserved_form() {
        assert!(matches!(
            parse_rich_text("\\mars_macro{common_ref"),
            Err(ParseError::InvalidRichText {
                message: "unterminated reserved rich text form",
            })
        ));
    }

    #[test]
    fn parse_proof_accepts_kind_then_content() {
        let (source_manager, mut token_stream) = lex_test_input(
            "proof sample_theorem::basic_proof { kind: \"text\"; content: \"See \\\\mars_def{metric_space}.\"; }",
        );

        let proof = parse_proof(&source_manager, &mut token_stream).unwrap();

        assert_eq!(proof.name.parts, vec!["sample_theorem", "basic_proof"]);
        assert_eq!(
            proof.kind,
            ProofKind::Text(RichText {
                components: vec![
                    RichTextComponent::Raw("See ".to_owned()),
                    RichTextComponent::ReservedForm {
                        kind: RichTextReservedFormKind::Def,
                        identifier: "metric_space".to_owned(),
                    },
                    RichTextComponent::Raw(".".to_owned()),
                ],
            })
        );
    }

    #[test]
    fn parse_proof_accepts_content_then_kind() {
        let (source_manager, mut token_stream) = lex_test_input(
            "proof sample_theorem::basic_proof { content: \"Body\"; kind: \"text\"; }",
        );

        let proof = parse_proof(&source_manager, &mut token_stream).unwrap();

        assert_eq!(proof.name.parts, vec!["sample_theorem", "basic_proof"]);
        assert_eq!(
            proof.kind,
            ProofKind::Text(RichText {
                components: vec![RichTextComponent::Raw("Body".to_owned())],
            })
        );
    }

    #[test]
    fn parse_proof_rejects_missing_content() {
        let (source_manager, mut token_stream) =
            lex_test_input("proof sample_theorem::basic_proof { kind: \"text\"; }");

        assert!(matches!(
            parse_proof(&source_manager, &mut token_stream),
            Err(ParseError::MissingRequiredField { field: "content" })
        ));
    }

    #[test]
    fn parse_proof_rejects_duplicate_kind() {
        let (source_manager, mut token_stream) = lex_test_input(
            "proof sample_theorem::basic_proof { kind: \"text\"; kind: \"text\"; content: \"Body\"; }",
        );

        assert!(matches!(
            parse_proof(&source_manager, &mut token_stream),
            Err(ParseError::DuplicateField { field: "kind" })
        ));
    }

    #[test]
    fn parse_proof_rejects_non_text_kind() {
        let (source_manager, mut token_stream) = lex_test_input(
            "proof sample_theorem::basic_proof { kind: \"latex\"; content: \"Body\"; }",
        );

        assert!(matches!(
            parse_proof(&source_manager, &mut token_stream),
            Err(ParseError::InvalidFieldValue {
                field: "kind",
                message: "proof kind must be \"text\"",
            })
        ));
    }
}
