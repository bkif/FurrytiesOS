//! Language grammar definitions and extension/filename detection for `furryties-code`.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Supported syntax highlighting languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LanguageId {
    Rust,
    TypeScript,
    JavaScript,
    Python,
    Toml,
    Json,
    Bash,
    C,
    Cpp,
    Markdown,
    #[default]
    PlainText,
}

impl LanguageId {
    pub fn from_path(path: &Path) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(name.as_str(), "cargo.toml" | "cargo.lock") {
            return Self::Toml;
        }
        if matches!(name.as_str(), "makefile" | ".bashrc" | ".zshrc" | "profiledef.sh") {
            return Self::Bash;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Self::Rust,
            "ts" | "tsx" | "mts" => Self::TypeScript,
            "js" | "jsx" | "mjs" | "cjs" => Self::JavaScript,
            "py" | "pyi" => Self::Python,
            "toml" => Self::Toml,
            "json" | "jsonc" => Self::Json,
            "sh" | "bash" | "zsh" => Self::Bash,
            "c" | "h" => Self::C,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" => Self::Cpp,
            "md" | "markdown" => Self::Markdown,
            _ => Self::PlainText,
        }
    }

    pub fn lsp_id(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::JavaScript => "javascript",
            Self::Python => "python",
            Self::Toml => "toml",
            Self::Json => "json",
            Self::Bash => "shellscript",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::Markdown => "markdown",
            Self::PlainText => "plaintext",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript",
            Self::JavaScript => "JavaScript",
            Self::Python => "Python",
            Self::Toml => "TOML",
            Self::Json => "JSON",
            Self::Bash => "Shell",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Markdown => "Markdown",
            Self::PlainText => "Plain Text",
        }
    }

    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::Rust | Self::TypeScript | Self::JavaScript | Self::C | Self::Cpp => Some("//"),
            Self::Python | Self::Toml | Self::Bash => Some("#"),
            Self::Json | Self::Markdown | Self::PlainText => None,
        }
    }

    pub fn supports_block_comment(self) -> bool {
        matches!(
            self,
            Self::Rust | Self::TypeScript | Self::JavaScript | Self::C | Self::Cpp
        )
    }

    pub fn supports_nested_block_comment(self) -> bool {
        matches!(self, Self::Rust)
    }

    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
                "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
                "super", "trait", "true", "type", "unsafe", "use", "where", "while",
            ],
            Self::TypeScript | Self::JavaScript => &[
                "as", "async", "await", "break", "case", "catch", "class", "const", "continue",
                "default", "delete", "do", "else", "enum", "export", "extends", "false", "finally",
                "for", "from", "function", "if", "implements", "import", "in", "instanceof",
                "interface", "let", "new", "null", "of", "private", "protected", "public",
                "readonly", "return", "static", "super", "switch", "this", "throw", "true", "try",
                "type", "typeof", "undefined", "var", "void", "while", "yield",
            ],
            Self::Python => &[
                "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
                "continue", "def", "del", "elif", "else", "except", "finally", "for", "from",
                "global", "if", "import", "in", "is", "lambda", "match", "nonlocal", "not", "or",
                "pass", "raise", "return", "try", "while", "with", "yield",
            ],
            Self::Bash => &[
                "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function",
                "if", "in", "local", "readonly", "return", "set", "then", "trap", "until", "while",
            ],
            Self::C => &[
                "auto", "break", "case", "const", "continue", "default", "do", "else", "enum",
                "extern", "for", "goto", "if", "inline", "register", "restrict", "return",
                "sizeof", "static", "struct", "switch", "typedef", "union", "volatile", "while",
            ],
            Self::Cpp => &[
                "alignas", "auto", "bool", "break", "case", "catch", "class", "concept", "const",
                "constexpr", "continue", "default", "delete", "do", "else", "enum", "explicit",
                "extern", "false", "for", "friend", "if", "inline", "mutable", "namespace", "new",
                "noexcept", "nullptr", "operator", "override", "private", "protected", "public",
                "requires", "return", "sizeof", "static", "struct", "switch", "template", "this",
                "throw", "true", "try", "typedef", "typename", "union", "using", "virtual", "void",
                "volatile", "while",
            ],
            Self::Json => &["true", "false", "null"],
            Self::Toml => &["true", "false"],
            Self::Markdown | Self::PlainText => &[],
        }
    }

    pub fn builtin_types(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &[
                "bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16",
                "u32", "u64", "u128", "usize", "f32", "f64", "String", "Vec", "Option", "Result",
                "Box", "Arc", "Rc", "HashMap", "BTreeMap", "PathBuf", "Path",
            ],
            Self::TypeScript => &[
                "string", "number", "boolean", "unknown", "never", "any", "Promise", "Record",
                "Array", "Map", "Set", "Partial", "Readonly",
            ],
            Self::Python => &[
                "int", "float", "str", "bool", "bytes", "list", "dict", "set", "tuple", "object",
            ],
            Self::C | Self::Cpp => &[
                "void", "char", "short", "int", "long", "float", "double", "signed", "unsigned",
                "size_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t", "int32_t", "int64_t",
                "std", "string", "vector",
            ],
            _ => &[],
        }
    }
}
