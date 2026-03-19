use crate::lexer::{Token, TokenKind, TokenStream};
use crate::source::{SourceManager, Span};

/// Representation of an identifier like `Foo::Bar::Baz`.
struct QualifiedName {
    parts: Vec<String>,
}

enum RichTextReservedFormKind {
    Def,
    Thm,
    Macro,
}

enum RichTextComponent {
    Raw(String),
    ReservedForm {
        kind: RichTextReservedFormKind,
        identifier: String,
    }
}

/// Parsed MArS-style rich text, e.g. supporting LaTeX-style math and MArS special
/// forms.
struct RichText {
    components: Vec<RichTextComponent>,
}

enum ProofKind {
    Text(RichText),
}

struct ProofNode {
    identifier: String,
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

fn parse_proof(token_stream: &mut TokenStream) -> Result<ProofNode, ParseError> {
    // TODO: better pattern.
    _ = expect_token_kind(
        token_stream.next(),
        TokenKind::Proof,
        Some("expected proof declaration"),
    )?;
    todo!()
}

#[cfg(test)]
mod tests {
    use super::parse_qualified_name;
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

    #[test]
    fn parse_qualified_name_parses_multiple_parts() {
        let (source_manager, mut token_stream) = lex_test_input("alpha::beta::gamma");

        let qualified_name = parse_qualified_name(&source_manager, &mut token_stream).unwrap();

        assert_eq!(qualified_name.parts, vec!["alpha", "beta", "gamma"]);
        assert!(token_stream.peek().is_none());
    }
}
