use crate::lexer::{Token, TokenKind, TokenStream};
use crate::source::{SourceManager, Span};

/// Representation of an identifier like `Foo::Bar::Baz`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct QualifiedName {
    parts: Vec<String>,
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

fn parse_proof(source_manager: &SourceManager, token_stream: &mut TokenStream) -> Result<ProofNode, ParseError> {
    // TODO: better pattern.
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
    todo!()
}

#[cfg(test)]
mod tests {
    use super::{
        parse_qualified_name, parse_rich_text, parse_string_literal, ParseError, RichText,
        RichTextComponent, RichTextReservedFormKind,
    };
    use crate::lexer::{lex, TokenStream};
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
}
