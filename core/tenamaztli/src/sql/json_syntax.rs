//! Colores y sangría de un JSON a partir de sus piezas. No pasa por
//! `serde_json::Value`: así un texto a medio escribir también se colorea, y dar
//! formato no pierde claves repetidas ni reescribe números o escapes.

use super::json::validate_json;
use super::syntax::{SyntaxKind, TextSpan, Utf16Converter};
use crate::error::Result;

const INDENTATION: &str = "  ";

#[derive(Clone, Copy)]
struct Token<'a> {
    start: usize,
    text: &'a str,
}

impl Token<'_> {
    fn opens(self) -> bool {
        matches!(self.text, "{" | "[")
    }

    fn closes(self) -> bool {
        matches!(self.text, "}" | "]")
    }
}

/// Los tramos sin color especial se omiten.
#[uniffi::export]
pub fn highlight_json(text: &str) -> Vec<TextSpan> {
    let tokens = tokenize(text);
    let mut converter = Utf16Converter::new(text);
    let mut open_brackets = Vec::new();
    let mut spans = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let is_key = tokens.get(index + 1).is_some_and(|next| next.text == ":");
        let kind = if token.opens() || token.closes() {
            Some(bracket_kind(token.text, &mut open_brackets))
        } else {
            value_kind(token.text, is_key)
        };
        if let Some(kind) = kind {
            spans.push(converter.span(token.start, token.start + token.text.len(), kind));
        }
    }
    spans
}

/// Solo cambia los espacios entre las piezas.
#[uniffi::export]
pub fn format_json(text: &str) -> Result<String> {
    validate_json(text)?;
    let tokens = tokenize(text);
    let mut formatted = String::with_capacity(text.len() * 2);
    let mut depth = 0;
    for (index, token) in tokens.iter().enumerate() {
        let follows_opening = index > 0 && tokens[index - 1].opens();
        if token.closes() {
            depth -= 1;
        }
        // Un `{}` vacío se queda junto.
        if follows_opening != token.closes() {
            break_line(&mut formatted, depth);
        }
        formatted.push_str(token.text);
        match token.text {
            "{" | "[" => depth += 1,
            "," => break_line(&mut formatted, depth),
            ":" => formatted.push(' '),
            _ => {}
        }
    }
    Ok(formatted)
}

/// El mismo JSON en una línea, sin espacios entre las piezas.
#[uniffi::export]
pub fn compact_json(text: &str) -> Result<String> {
    validate_json(text)?;
    Ok(tokenize(text).iter().map(|token| token.text).collect())
}

fn break_line(text: &mut String, depth: usize) {
    text.push('\n');
    text.push_str(&INDENTATION.repeat(depth));
}

pub fn bracket_kind<'a>(bracket: &'a str, open_brackets: &mut Vec<&'a str>) -> SyntaxKind {
    if matches!(bracket, "{" | "[") {
        open_brackets.push(bracket);
        return bracket_at(open_brackets.len());
    }
    let expected = if bracket == "}" { "{" } else { "[" };
    if open_brackets.last() != Some(&expected) {
        return SyntaxKind::UnmatchedBracket;
    }
    let kind = bracket_at(open_brackets.len());
    open_brackets.pop();
    kind
}

fn bracket_at(depth: usize) -> SyntaxKind {
    SyntaxKind::Bracket {
        level: u32::try_from(depth - 1).unwrap_or(u32::MAX),
    }
}

fn value_kind(text: &str, is_key: bool) -> Option<SyntaxKind> {
    match text {
        "true" | "false" | "null" => Some(SyntaxKind::Keyword),
        _ if text.starts_with('"') && is_key => Some(SyntaxKind::Key),
        _ if text.starts_with('"') => Some(SyntaxKind::Text),
        _ if text.starts_with(|first: char| first == '-' || first.is_ascii_digit()) => {
            Some(SyntaxKind::Number)
        }
        _ => None,
    }
}

fn tokenize(text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut start = 0;
    while let Some(first) = text[start..].chars().next() {
        if first.is_whitespace() {
            start += first.len_utf8();
            continue;
        }
        let length = token_length(&text[start..], first);
        tokens.push(Token {
            start,
            text: &text[start..start + length],
        });
        start += length;
    }
    tokens
}

fn token_length(rest: &str, first: char) -> usize {
    match first {
        '"' => string_length(rest),
        _ if is_symbol(first) => first.len_utf8(),
        _ => rest
            .find(|c: char| c.is_whitespace() || c == '"' || is_symbol(c))
            .unwrap_or(rest.len()),
    }
}

/// Un texto sin cerrar llega hasta el final de su línea, para no teñir el resto.
fn string_length(rest: &str) -> usize {
    let mut is_escaped = false;
    for (index, byte) in rest.bytes().enumerate().skip(1) {
        match byte {
            b'\n' => return index,
            _ if is_escaped => is_escaped = false,
            b'\\' => is_escaped = true,
            b'"' => return index + 1,
            _ => {}
        }
    }
    rest.len()
}

fn is_symbol(c: char) -> bool {
    matches!(c, '{' | '}' | '[' | ']' | ',' | ':')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlighted(text: &str) -> Vec<(String, SyntaxKind)> {
        let units: Vec<u16> = text.encode_utf16().collect();
        highlight_json(text)
            .into_iter()
            .map(|span| {
                let start = span.start as usize;
                let slice = &units[start..start + span.length as usize];
                (String::from_utf16_lossy(slice), span.kind)
            })
            .collect()
    }

    fn bracket(text: &str, level: u32) -> (String, SyntaxKind) {
        (text.into(), SyntaxKind::Bracket { level })
    }

    #[test]
    fn colors_each_piece_and_each_level() {
        assert_eq!(
            highlighted(r#"{"🌮" : ["a\"}", -1.5e3, null]}"#),
            [
                bracket("{", 0),
                (r#""🌮""#.into(), SyntaxKind::Key),
                bracket("[", 1),
                (r#""a\"}""#.into(), SyntaxKind::Text),
                ("-1.5e3".into(), SyntaxKind::Number),
                ("null".into(), SyntaxKind::Keyword),
                bracket("]", 1),
                bracket("}", 0),
            ]
        );
    }

    #[test]
    fn colors_unfinished_text() {
        assert_eq!(
            highlighted("{\"a: 1,\n]}"),
            [
                bracket("{", 0),
                ("\"a: 1,".into(), SyntaxKind::Text),
                ("]".into(), SyntaxKind::UnmatchedBracket),
                bracket("}", 0),
            ]
        );
        assert_eq!(highlighted("\"a\\").len(), 1);
        assert_eq!(highlighted("ñ hola"), []);
    }

    #[test]
    fn formats_with_the_layout_of_the_documents() {
        for text in [
            r#"{"a":[1,{"b":{}}],"c":[],"d":"x: {,}"}"#,
            "[[],[[1]]]",
            "[1]",
            "5",
        ] {
            let value: serde_json::Value = serde_json::from_str(text).unwrap();
            let formatted = format_json(text).unwrap();
            assert_eq!(formatted, format!("{value:#}"));
            assert_eq!(compact_json(&formatted).unwrap(), text);
        }
        assert!(format_json("{\"a\":}").is_err());
        assert!(compact_json("[1").is_err());
    }

    #[test]
    fn formatting_only_moves_spaces() {
        let text = r#"{"a":1.50,"a":12345678901234567890123,"b":"\u00f1\/","c":1E5}"#;
        let formatted = format_json(text).unwrap();
        assert!(formatted.contains(r#""b": "\u00f1\/""#));
        assert_eq!(compact_json(&formatted).unwrap(), text);
    }
}
