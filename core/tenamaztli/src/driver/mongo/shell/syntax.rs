use super::command::{Action, Command, Write};
use super::lexer::{Token, TokenKind, lex, lex_code};
use super::{is_command, parse_request};
use crate::error::Result;
use crate::sql::{StatementRisk, SyntaxKind, TextSpan, Utf16Converter, bracket_kind};

const CREDENTIAL_WORDS: [&str; 4] = ["createUser", "updateUser", "changeUserPassword", "pwd"];

/// Colores del editor de `MongoDB`. Los tramos sin color especial se omiten.
#[uniffi::export]
pub fn highlight_mongo(text: &str) -> Vec<TextSpan> {
    let tokens = lex(text);
    let mut converter = Utf16Converter::new(text);
    let mut open_brackets = Vec::new();
    let mut spans = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let is_key = tokens.get(index + 1).is_some_and(|next| next.text == ":");
        let is_bracket = (token.opens() || token.closes()) && !matches!(token.text, "(" | ")");
        let kind = if is_bracket {
            Some(bracket_kind(token.text, &mut open_brackets))
        } else {
            syntax_kind(token, is_key)
        };
        if let Some(kind) = kind {
            spans.push(converter.span(token.start, token.end(), kind));
        }
    }
    spans
}

fn syntax_kind(token: &Token, is_key: bool) -> Option<SyntaxKind> {
    match token.kind {
        TokenKind::Comment => Some(SyntaxKind::Comment),
        TokenKind::Word | TokenKind::Text if is_key => Some(SyntaxKind::Key),
        TokenKind::Text | TokenKind::Regex | TokenKind::Unfinished => Some(SyntaxKind::Text),
        TokenKind::Number => Some(SyntaxKind::Number),
        TokenKind::Word if matches!(token.text, "true" | "false" | "null" | "new") => {
            Some(SyntaxKind::Keyword)
        }
        TokenKind::Word | TokenKind::Symbol => None,
    }
}

/// Cada comando sin su `;` ni los comentarios que lo rodean. Un filtro es siempre
/// uno solo.
#[uniffi::export]
pub fn split_mongo(text: &str) -> Vec<TextSpan> {
    let mut converter = Utf16Converter::new(text);
    if !is_command(text) {
        return vec![converter.span(0, text.len(), SyntaxKind::Statement)];
    }
    command_ranges(&lex_code(text))
        .into_iter()
        .map(|(start, end)| converter.span(start, end, SyntaxKind::Statement))
        .collect()
}

/// El `;` es opcional: un `db` tras cerrar un paréntesis también empieza otro
/// comando.
fn command_ranges(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    let mut depth: usize = 0;
    let mut previous = "";
    for token in tokens {
        let is_outside = depth == 0;
        let is_separator = is_outside && token.text == ";";
        if is_separator || (is_outside && token.text == "db" && previous == ")") {
            ranges.extend(current.take());
        }
        if !is_separator {
            let start = current.map_or(token.start, |(start, _)| start);
            current = Some((start, token.end()));
        }
        if token.opens() {
            depth += 1;
        } else if token.closes() {
            depth = depth.saturating_sub(1);
        }
        previous = token.text;
    }
    ranges.extend(current);
    ranges
}

/// Falla si el texto no se entiende, para no dejar a medias varios comandos.
#[uniffi::export]
pub fn mongo_risk(text: &str) -> Result<StatementRisk> {
    if !is_command(text) {
        return parse_request(text).map(|_| StatementRisk::None);
    }
    let Action::Write(write) = Command::parse(text)?.action else {
        return Ok(StatementRisk::None);
    };
    let filter = match write {
        Write::Output(_) => return Ok(StatementRisk::Irreversible),
        Write::Delete { filter, is_many } if is_many => filter,
        Write::Update(update) if update.is_many => update.filter,
        _ => return Ok(StatementRisk::None),
    };
    Ok(if filter.is_empty() {
        StatementRisk::MissingWhere
    } else {
        StatementRisk::ChangesRows
    })
}

/// Indica si guardar el texto en disco dejaría una contraseña a la vista.
#[uniffi::export]
pub fn mongo_mentions_credentials(text: &str) -> bool {
    let tokens = lex_code(text);
    let is_authentication = |words: &[Token]| words[0].text == "auth" && words[1].text == "(";
    tokens.windows(2).any(is_authentication)
        || tokens
            .iter()
            .any(|token| CREDENTIAL_WORDS.contains(&token.text.trim_matches(['"', '\''])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::json_syntax::highlight_json;

    fn slice(text: &str, span: TextSpan) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        let start = span.start as usize;
        String::from_utf16_lossy(&units[start..start + span.length as usize])
    }

    fn commands(text: &str) -> Vec<String> {
        let spans = split_mongo(text).into_iter();
        spans.map(|span| slice(text, span)).collect()
    }

    #[test]
    fn splits_commands_with_or_without_semicolon() {
        let text = "// 🌮; db\ndb.a.find({x: ';'}); db.b.find({db: 1})\ndb.c.find() // fin";
        assert_eq!(
            commands(text),
            ["db.a.find({x: ';'})", "db.b.find({db: 1})", "db.c.find()"]
        );
        assert_eq!(commands("db.a.find(;)"), ["db.a.find(;)"]);
        assert_eq!(commands("{\"a\": \";\"}"), ["{\"a\": \";\"}"]);
        assert_eq!(commands(""), [""]);
    }

    #[test]
    fn asks_before_changing_many_documents() {
        for (text, risk) in [
            ("", StatementRisk::None),
            ("{a: 1}", StatementRisk::None),
            ("db.t.find()", StatementRisk::None),
            ("db.t.insertOne({})", StatementRisk::None),
            ("db.t.updateOne({}, {$set: {a: 1}})", StatementRisk::None),
            (
                "db.t.updateMany({a: 1}, {$set: {a: 1}})",
                StatementRisk::ChangesRows,
            ),
            (
                "db.t.updateMany({}, {$set: {a: 1}})",
                StatementRisk::MissingWhere,
            ),
            ("db.t.deleteMany({a: 1})", StatementRisk::ChangesRows),
            ("db.t.deleteMany({})", StatementRisk::MissingWhere),
            ("db.t.aggregate([{$out: 'x'}])", StatementRisk::Irreversible),
        ] {
            assert_eq!(mongo_risk(text), Ok(risk), "{text}");
        }
        for text in [
            "db.t.drop()",
            "print('x')",
            "show collections",
            "[1]",
            "{a:",
        ] {
            assert!(mongo_risk(text).is_err(), "{text}");
        }
    }

    #[test]
    fn colors_commands_and_keeps_the_colors_of_a_json() {
        let text = "db.t.find({a: 'x'}) // fin";
        let spans: Vec<(String, SyntaxKind)> = highlight_mongo(text)
            .into_iter()
            .map(|span| (slice(text, span), span.kind))
            .collect();
        assert_eq!(
            spans,
            [
                ("{".into(), SyntaxKind::Bracket { level: 0 }),
                ("a".into(), SyntaxKind::Key),
                ("'x'".into(), SyntaxKind::Text),
                ("}".into(), SyntaxKind::Bracket { level: 0 }),
                ("// fin".into(), SyntaxKind::Comment),
            ]
        );
        for json in [r#"{"🌮": ["a\"}", -1.5e3, null, true]}"#, "{\"a: 1,\n]}"] {
            assert_eq!(highlight_mongo(json), highlight_json(json), "{json}");
        }
    }

    #[test]
    fn recognizes_commands_with_credentials() {
        assert!(mongo_mentions_credentials(
            "db.createUser({user: 'a', pwd: 'x'})"
        ));
        assert!(mongo_mentions_credentials("db.auth('a', 'x')"));
        assert!(mongo_mentions_credentials(
            "db.runCommand({x: 1, 'pwd': 'x'})"
        ));
        assert!(!mongo_mentions_credentials("db.auth.find({a: 1})"));
        assert!(!mongo_mentions_credentials("db.t.find({nombre: 'pwd1'})"));
    }
}
