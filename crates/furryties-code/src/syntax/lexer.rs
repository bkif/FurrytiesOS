//! Stateful incremental line lexer supporting comments, strings, numbers,
//! keywords, types, attributes/decorators, macros, and Markdown syntax.

use crate::syntax::languages::LanguageId;
use serde::{Deserialize, Serialize};

/// Semantic syntax token classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TokenKind {
    Plain,
    Keyword,
    TypeName,
    Function,
    Macro,
    Attribute,
    StringLit,
    NumberLit,
    Comment,
    Operator,
    Punctuation,
    Heading,
    Property,
}

/// Byte span token within a single source line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyntaxToken {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

/// Cross-line lexer state carried between adjacent lines for incremental re-highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineLexState {
    pub block_comment_depth: u16,
    pub in_triple_string: bool,
}

/// Tokenizes a single line given `lang` and incoming `LineLexState`, returning
/// `(tokens, outgoing_state)`.
pub fn lex_line(lang: LanguageId, line: &str, mut state: LineLexState) -> (Vec<SyntaxToken>, LineLexState) {
    if lang == LanguageId::PlainText {
        if line.is_empty() {
            return (Vec::new(), state);
        }
        return (
            vec![SyntaxToken {
                start: 0,
                end: line.len(),
                kind: TokenKind::Plain,
            }],
            state,
        );
    }

    if lang == LanguageId::Markdown {
        return (lex_markdown_line(line), state);
    }

    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    let line_comment = lang.line_comment();
    let block_ok = lang.supports_block_comment();
    let nested_ok = lang.supports_nested_block_comment();

    while i < len {
        // Ongoing multi-line block comment
        if state.block_comment_depth > 0 {
            let start = i;
            while i < len && state.block_comment_depth > 0 {
                if nested_ok && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    state.block_comment_depth += 1;
                    i += 2;
                } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    state.block_comment_depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::Comment,
            });
            continue;
        }

        // Ongoing Python triple-quoted string
        if state.in_triple_string {
            let start = i;
            while i < len {
                if i + 2 < len && (&bytes[i..i + 3] == b"\"\"\"" || &bytes[i..i + 3] == b"'''") {
                    i += 3;
                    state.in_triple_string = false;
                    break;
                }
                i += 1;
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::StringLit,
            });
            continue;
        }

        // Whitespace
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }

        // Line comment
        if let Some(lc) = line_comment {
            if line[i..].starts_with(lc) {
                tokens.push(SyntaxToken {
                    start: i,
                    end: len,
                    kind: TokenKind::Comment,
                });
                break;
            }
        }

        // Block comment start
        if block_ok && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let start = i;
            state.block_comment_depth = 1;
            i += 2;
            while i < len && state.block_comment_depth > 0 {
                if nested_ok && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    state.block_comment_depth += 1;
                    i += 2;
                } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    state.block_comment_depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::Comment,
            });
            continue;
        }

        // Rust attribute `#[...]` or `#![...]` / C preprocessor `#include` / Python decorator `@foo`
        if (lang == LanguageId::Rust && bytes[i] == b'#' && (line[i..].starts_with("#[") || line[i..].starts_with("#![")))
            || (matches!(lang, LanguageId::C | LanguageId::Cpp) && bytes[i] == b'#')
            || (lang == LanguageId::Python && bytes[i] == b'@')
        {
            let start = i;
            i += 1;
            while i < len && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::Attribute,
            });
            continue;
        }

        // Python triple-quoted string start
        if lang == LanguageId::Python
            && i + 2 < len
            && (&bytes[i..i + 3] == b"\"\"\"" || &bytes[i..i + 3] == b"'''")
        {
            let delim = &bytes[i..i + 3];
            let start = i;
            i += 3;
            let mut closed = false;
            while i + 2 < len {
                if &bytes[i..i + 3] == delim {
                    i += 3;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                i = len;
                state.in_triple_string = true;
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::StringLit,
            });
            continue;
        }

        // Quoted strings
        if bytes[i] == b'"' || (bytes[i] == b'\'' && lang != LanguageId::Rust) || bytes[i] == b'`' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            // JSON property key detection (`"key":`)
            let mut kind = TokenKind::StringLit;
            if lang == LanguageId::Json {
                let rest = line[i..].trim_start();
                if rest.starts_with(':') {
                    kind = TokenKind::Property;
                }
            }
            tokens.push(SyntaxToken { start, end: i, kind });
            continue;
        }

        // Numbers (hex 0x, bin 0b, float, underscored)
        if bytes[i].is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::NumberLit,
            });
            continue;
        }

        // Identifiers, keywords, types, functions, macros, TOML keys
        if is_ident_start(bytes[i]) {
            let start = i;
            i += 1;
            while i < len && is_ident_cont(bytes[i]) {
                i += 1;
            }
            let ident = &line[start..i];
            let kind = classify_ident(lang, ident, &line[i..]);
            tokens.push(SyntaxToken { start, end: i, kind });
            continue;
        }

        // Operators vs Punctuation
        let start = i;
        let ch = line[i..].chars().next().unwrap();
        i += ch.len_utf8();
        let kind = match ch {
            '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | '&' | '|' | '^' | '~' | '?' => {
                TokenKind::Operator
            }
            _ => TokenKind::Punctuation,
        };
        tokens.push(SyntaxToken { start, end: i, kind });
    }

    (tokens, state)
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn classify_ident(lang: LanguageId, ident: &str, trailing: &str) -> TokenKind {
    if lang.keywords().contains(&ident) {
        return TokenKind::Keyword;
    }
    if lang.builtin_types().contains(&ident) {
        return TokenKind::TypeName;
    }
    if lang == LanguageId::Rust && trailing.starts_with('!') {
        return TokenKind::Macro;
    }
    if lang == LanguageId::Toml && trailing.trim_start().starts_with('=') {
        return TokenKind::Property;
    }
    if trailing.starts_with('(') {
        return TokenKind::Function;
    }
    if ident
        .chars()
        .next()
        .map(|c| c.is_ascii_uppercase())
        .unwrap_or(false)
        && ident.chars().any(|c| c.is_ascii_lowercase())
    {
        return TokenKind::TypeName;
    }
    TokenKind::Plain
}

fn lex_markdown_line(line: &str) -> Vec<SyntaxToken> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return vec![SyntaxToken {
            start: 0,
            end: line.len(),
            kind: TokenKind::Heading,
        }];
    }
    if trimmed.starts_with("```") {
        return vec![SyntaxToken {
            start: 0,
            end: line.len(),
            kind: TokenKind::Keyword,
        }];
    }
    let mut tokens = Vec::new();
    let mut i = 0;
    let bytes = line.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'`' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::StringLit,
            });
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b'`' {
                i += 1;
            }
            tokens.push(SyntaxToken {
                start,
                end: i,
                kind: TokenKind::Plain,
            });
        }
    }
    tokens
}
