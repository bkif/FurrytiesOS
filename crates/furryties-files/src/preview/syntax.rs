//! Lightweight multi-language syntax highlighter for the `furryties-files` preview
//! pane mapping token kinds onto `ThemeTokens` colors.

use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::ColorRGBA;

/// Semantic syntax token classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxKind {
    Plain,
    Keyword,
    TypeName,
    StringLit,
    Number,
    Comment,
    Punctuation,
}

/// A highlighted span on a single source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxSpan {
    pub text: String,
    pub kind: SyntaxKind,
}

/// Maps a [`SyntaxKind`] onto a Material You 3 color from `theme`.
pub fn color_for_syntax(kind: SyntaxKind, theme: &ThemeTokens) -> ColorRGBA {
    match kind {
        SyntaxKind::Plain => ColorRGBA::from_hex(&theme.on_surface, 1.0),
        SyntaxKind::Keyword => ColorRGBA::from_hex(&theme.primary, 1.0),
        SyntaxKind::TypeName => ColorRGBA::from_hex(&theme.tertiary, 1.0),
        SyntaxKind::StringLit => ColorRGBA::from_hex(&theme.ansi_16[2], 1.0),
        SyntaxKind::Number => ColorRGBA::from_hex(&theme.ansi_16[3], 1.0),
        SyntaxKind::Comment => ColorRGBA::from_hex(&theme.on_surface_variant, 0.72),
        SyntaxKind::Punctuation => ColorRGBA::from_hex(&theme.outline, 0.9),
    }
}

/// Tokenizes a single line of source code given its lowercase file extension (`rs`, `py`, `ts`, `sh`, `toml`, `json`, `c`).
pub fn highlight_line(ext: &str, line: &str) -> Vec<SyntaxSpan> {
    let hash_comments = matches!(ext, "py" | "sh" | "bash" | "zsh" | "toml" | "yaml" | "yml");
    let keywords = keywords_for_ext(ext);
    let chars: Vec<char> = line.chars().collect();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        // Line comment (`//` or `#`)
        if (chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '/')
            || (hash_comments && chars[i] == '#')
        {
            spans.push(SyntaxSpan {
                text: chars[i..].iter().collect(),
                kind: SyntaxKind::Comment,
            });
            break;
        }

        // Quoted string literal
        if chars[i] == '"' || chars[i] == '\'' {
            let quote = chars[i];
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            spans.push(SyntaxSpan {
                text: chars[start..i].iter().collect(),
                kind: SyntaxKind::StringLit,
            });
            continue;
        }

        // Numeric literal
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_')
            {
                i += 1;
            }
            spans.push(SyntaxSpan {
                text: chars[start..i].iter().collect(),
                kind: SyntaxKind::Number,
            });
            continue;
        }

        // Identifier / keyword / PascalCase type
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = if keywords.contains(&word.as_str()) {
                SyntaxKind::Keyword
            } else if word.chars().next().map_or(false, |c| c.is_ascii_uppercase()) {
                SyntaxKind::TypeName
            } else {
                SyntaxKind::Plain
            };
            spans.push(SyntaxSpan { text: word, kind });
            continue;
        }

        // Whitespace or punctuation
        let start = i;
        let is_ws = chars[i].is_whitespace();
        while i < chars.len()
            && chars[i].is_whitespace() == is_ws
            && !chars[i].is_ascii_alphanumeric()
            && chars[i] != '_'
            && chars[i] != '"'
            && chars[i] != '\''
            && !(chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '/')
            && !(hash_comments && chars[i] == '#')
        {
            i += 1;
        }
        spans.push(SyntaxSpan {
            text: chars[start..i].iter().collect(),
            kind: if is_ws {
                SyntaxKind::Plain
            } else {
                SyntaxKind::Punctuation
            },
        });
    }

    spans
}

fn keywords_for_ext(ext: &str) -> &'static [&'static str] {
    match ext {
        "rs" => &[
            "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "for", "while", "loop",
            "if", "else", "match", "return", "use", "mod", "async", "await", "const", "static",
            "where", "type", "unsafe", "true", "false", "self", "Self",
        ],
        "ts" | "tsx" | "js" | "jsx" => &[
            "function", "const", "let", "var", "return", "if", "else", "for", "while", "import",
            "export", "from", "interface", "type", "class", "async", "await", "new", "true",
            "false", "null", "undefined",
        ],
        "py" => &[
            "def", "class", "return", "if", "elif", "else", "for", "while", "import", "from",
            "as", "with", "try", "except", "async", "await", "None", "True", "False", "lambda",
        ],
        "sh" | "bash" | "zsh" => &[
            "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "case",
            "esac", "function", "local", "export", "return", "exit", "set",
        ],
        "c" | "h" | "cpp" | "hpp" => &[
            "int", "char", "void", "float", "double", "struct", "enum", "typedef", "const",
            "static", "return", "if", "else", "for", "while", "switch", "case", "sizeof",
            "class", "namespace", "template", "auto", "nullptr",
        ],
        "json" | "toml" | "yaml" | "yml" => &["true", "false", "null"],
        _ => &[],
    }
}
