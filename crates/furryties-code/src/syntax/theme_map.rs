//! Maps semantic [`TokenKind`] syntax highlights onto active FurrytiesOS
//! Material You [`ThemeTokens`] (HCT + ANSI 16 accents).

use crate::syntax::lexer::TokenKind;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::ColorRGBA;

/// Resolves a [`TokenKind`] to an RGBA highlight color derived from `theme`.
pub fn token_color(kind: TokenKind, theme: &ThemeTokens) -> ColorRGBA {
    let hex = match kind {
        TokenKind::Plain => &theme.on_surface,
        TokenKind::Keyword => &theme.primary,
        TokenKind::TypeName => &theme.ansi_16[6],      // cyan
        TokenKind::Function => &theme.ansi_16[4],      // blue
        TokenKind::Macro => &theme.tertiary,           // pink/mauve
        TokenKind::Attribute => &theme.ansi_16[3],     // yellow
        TokenKind::StringLit => &theme.ansi_16[2],     // green
        TokenKind::NumberLit => &theme.ansi_16[11],    // bright yellow
        TokenKind::Comment => &theme.on_surface_variant,
        TokenKind::Operator => &theme.secondary,
        TokenKind::Punctuation => &theme.outline,
        TokenKind::Heading => &theme.primary,
        TokenKind::Property => &theme.ansi_16[12],     // bright blue
    };
    let alpha = if kind == TokenKind::Comment { 0.72 } else { 1.0 };
    ColorRGBA::from_hex(hex, alpha)
}
