use mongodb::bson::oid::ObjectId;
use mongodb::bson::{Bson, DateTime, Decimal128, Document, Regex, Uuid};

use super::super::invalid_query;
use super::lexer::{Token, TokenKind, lex_code};
use crate::error::{ConnectionError, Result};

/// El de `BSON`. También evita agotar la pila con un texto malicioso.
const MAX_DEPTH: usize = 100;
const EXCERPT_LENGTH: usize = 30;
const REGEX_FLAGS: &str = "imsux";

/// Claves con las que el JSON extendido marca un tipo. En la consola serían un
/// documento común, pero Comalli muestra y copia los documentos así.
const EXTENDED_TYPES: [&str; 10] = [
    "$oid",
    "$date",
    "$numberInt",
    "$numberLong",
    "$numberDouble",
    "$numberDecimal",
    "$uuid",
    "$binary",
    "$timestamp",
    "$regularExpression",
];

/// Lee los valores literales de JavaScript y los tipos de `mongosh`.
pub struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token<'a>>,
    position: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            tokens: lex_code(text),
            position: 0,
            depth: 0,
        }
    }

    pub fn is_at_end(&self) -> bool {
        self.position == self.tokens.len()
    }

    pub fn is_at(&self, symbol: &str) -> bool {
        self.tokens
            .get(self.position)
            .is_some_and(|token| token.kind == TokenKind::Symbol && token.text == symbol)
    }

    pub fn take(&mut self, symbol: &str) -> bool {
        let is_there = self.is_at(symbol);
        self.position += usize::from(is_there);
        is_there
    }

    pub fn expect(&mut self, symbol: &str) -> Result<()> {
        if self.take(symbol) {
            Ok(())
        } else {
            Err(self.unexpected(&format!("se esperaba «{symbol}»")))
        }
    }

    pub fn expect_end(&self) -> Result<()> {
        if self.is_at_end() {
            Ok(())
        } else {
            Err(self.unexpected("sobra texto"))
        }
    }

    pub fn word(&mut self) -> Result<&'a str> {
        match self.tokens.get(self.position) {
            Some(token) if token.kind == TokenKind::Word => {
                self.position += 1;
                Ok(token.text)
            }
            _ => Err(self.unexpected("se esperaba un nombre")),
        }
    }

    /// No da un número de línea: el texto puede ser una parte de lo escrito.
    fn unexpected(&self, problem: &str) -> ConnectionError {
        let Some(token) = self.tokens.get(self.position) else {
            return invalid_query(format!("{problem} al final"));
        };
        let line = self.text[token.start..].lines().next().unwrap_or_default();
        let excerpt: String = line.chars().take(EXCERPT_LENGTH).collect();
        invalid_query(format!("{problem} en «{excerpt}»"))
    }

    pub fn value(&mut self) -> Result<Bson> {
        let Some(token) = self.tokens.get(self.position).copied() else {
            return Err(self.unexpected("falta un valor"));
        };
        let value = match token.kind {
            TokenKind::Number => number(token.text),
            TokenKind::Text => string(token.text).map(Bson::String),
            TokenKind::Regex => regex(token.text),
            TokenKind::Word => return self.named_value(token.text),
            TokenKind::Unfinished => return Err(self.unexpected("falta cerrar el texto")),
            _ if token.opens() && token.text != "(" => return self.nested(token.text),
            _ => return Err(self.unexpected("se esperaba un valor")),
        };
        let value = value.ok_or_else(|| self.unexpected("valor inválido"))?;
        self.position += 1;
        Ok(value)
    }

    fn nested(&mut self, opening: &str) -> Result<Bson> {
        if self.depth == MAX_DEPTH {
            return Err(invalid_query("hay demasiados niveles anidados"));
        }
        self.depth += 1;
        self.position += 1;
        let value = if opening == "{" {
            self.object()
        } else {
            self.list("]").map(Bson::Array)
        };
        self.depth -= 1;
        value
    }

    fn object(&mut self) -> Result<Bson> {
        let mut document = Document::new();
        while !self.take("}") {
            let key = self.key()?;
            self.expect(":")?;
            document.insert(key, self.value()?);
            if !self.is_at("}") {
                self.expect(",")?;
            }
        }
        typed(document)
    }

    fn key(&mut self) -> Result<String> {
        let token = self.tokens.get(self.position);
        let key = token.and_then(|token| match token.kind {
            TokenKind::Word | TokenKind::Number => Some(token.text.to_owned()),
            TokenKind::Text => string(token.text),
            _ => None,
        });
        let key = key.ok_or_else(|| self.unexpected("se esperaba el nombre de un campo"))?;
        self.position += 1;
        Ok(key)
    }

    /// Los valores que faltan hasta `closing`, que admite una coma final.
    fn list(&mut self, closing: &str) -> Result<Vec<Bson>> {
        let mut values = Vec::new();
        while !self.take(closing) {
            values.push(self.value()?);
            if !self.is_at(closing) {
                self.expect(",")?;
            }
        }
        Ok(values)
    }

    pub fn arguments(&mut self) -> Result<Vec<Bson>> {
        self.expect("(")?;
        self.list(")")
    }

    fn named_value(&mut self, name: &str) -> Result<Bson> {
        let constant = match name {
            "true" => Some(Bson::Boolean(true)),
            "false" => Some(Bson::Boolean(false)),
            "null" => Some(Bson::Null),
            _ => None,
        };
        if let Some(constant) = constant {
            self.position += 1;
            return Ok(constant);
        }
        let start = self.position;
        self.position += usize::from(name == "new");
        let name = self.word()?;
        if !self.is_at("(") {
            self.position = start;
            return Err(self.unexpected("no se admiten variables ni expresiones"));
        }
        let arguments = self.arguments()?;
        construct(name, &arguments).ok_or_else(|| {
            self.position = start;
            self.unexpected("valor inválido o no disponible")
        })
    }
}

fn typed(document: Document) -> Result<Bson> {
    let is_extended = document
        .keys()
        .next()
        .is_some_and(|key| EXTENDED_TYPES.contains(&key.as_str()));
    let value = Bson::Document(document);
    if !is_extended {
        return Ok(value);
    }
    Bson::try_from(value.into_relaxed_extjson()).map_err(invalid_query)
}

/// Un entero que no cabe en 32 bits se guarda en 64, sin perder precisión como en
/// `mongosh`.
fn number(text: &str) -> Option<Bson> {
    match text.parse::<i64>() {
        Ok(number) => Some(i32::try_from(number).map_or(Bson::Int64(number), Bson::Int32)),
        Err(_) => text.parse().ok().map(Bson::Double),
    }
}

fn regex(text: &str) -> Option<Bson> {
    let (pattern, options) = text.strip_prefix('/')?.rsplit_once('/')?;
    let is_known = options.chars().all(|flag| REGEX_FLAGS.contains(flag));
    let regex = Regex {
        pattern: pattern.replace("\\/", "/").try_into().ok()?,
        options: options.try_into().ok()?,
    };
    is_known.then_some(Bson::RegularExpression(regex))
}

/// Pasa por UTF-16 porque `\u` puede escribir un carácter en dos mitades.
fn string(quoted: &str) -> Option<String> {
    let content = &quoted[1..quoted.len() - 1];
    if quoted.starts_with('`') && content.contains("${") {
        return None;
    }
    let mut units: Vec<u16> = Vec::with_capacity(content.len());
    let mut characters = content.chars();
    while let Some(c) = characters.next() {
        if c == '\\' {
            unescape(&mut characters, &mut units)?;
        } else {
            units.extend(c.encode_utf16(&mut [0; 2]).iter());
        }
    }
    String::from_utf16(&units).ok()
}

fn unescape(characters: &mut std::str::Chars, units: &mut Vec<u16>) -> Option<()> {
    let c = match characters.next()? {
        '\n' => return Some(()),
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        'b' => '\u{8}',
        'f' => '\u{c}',
        'v' => '\u{b}',
        '0' => '\0',
        'x' => {
            units.push(hexadecimal(characters, 2)?);
            return Some(());
        }
        'u' if characters.as_str().starts_with('{') => {
            let (code, rest) = characters.as_str()[1..].split_once('}')?;
            *characters = rest.chars();
            char::from_u32(u32::from_str_radix(code, 16).ok()?)?
        }
        'u' => {
            units.push(hexadecimal(characters, 4)?);
            return Some(());
        }
        other => other,
    };
    units.extend(c.encode_utf16(&mut [0; 2]).iter());
    Some(())
}

fn hexadecimal(characters: &mut std::str::Chars, length: usize) -> Option<u16> {
    let digits: String = characters.take(length).collect();
    let is_complete = digits.len() == length && digits.chars().all(|c| c.is_ascii_hexdigit());
    is_complete.then(|| u16::from_str_radix(&digits, 16).ok())?
}

fn construct(name: &str, arguments: &[Bson]) -> Option<Bson> {
    let argument = match arguments {
        [] => None,
        [argument] => Some(argument),
        _ => return None,
    };
    match name {
        "ObjectId" => object_id(argument),
        "ISODate" | "Date" => date(argument, name == "ISODate"),
        "NumberInt" | "Int32" => plain_text(argument?)?.parse().ok().map(Bson::Int32),
        "NumberLong" | "Long" => plain_text(argument?)?.parse().ok().map(Bson::Int64),
        "Double" => plain_text(argument?)?.parse().ok().map(Bson::Double),
        "NumberDecimal" | "Decimal128" => {
            let number: Decimal128 = plain_text(argument?)?.parse().ok()?;
            Some(Bson::Decimal128(number))
        }
        "UUID" => match argument? {
            Bson::String(text) => Uuid::parse_str(text).ok().map(Bson::from),
            _ => None,
        },
        _ => None,
    }
}

fn plain_text(value: &Bson) -> Option<String> {
    match value {
        Bson::String(text) => Some(text.clone()),
        Bson::Int32(number) => Some(number.to_string()),
        Bson::Int64(number) => Some(number.to_string()),
        Bson::Double(number) => Some(number.to_string()),
        _ => None,
    }
}

fn object_id(argument: Option<&Bson>) -> Option<Bson> {
    let id = match argument {
        None => ObjectId::new(),
        Some(Bson::String(text)) => ObjectId::parse_str(text).ok()?,
        Some(_) => return None,
    };
    Some(Bson::ObjectId(id))
}

/// Sin zona horaria, `ISODate` usa UTC. `Date` usaría la de la Mac: mejor exigirla
/// que guardar otra hora.
fn date(argument: Option<&Bson>, assumes_utc: bool) -> Option<Bson> {
    let date = match argument {
        None => DateTime::now(),
        Some(Bson::Int32(milliseconds)) => DateTime::from_millis((*milliseconds).into()),
        Some(Bson::Int64(milliseconds)) => DateTime::from_millis(*milliseconds),
        Some(Bson::String(text)) => {
            let is_only_day = text.len() == "2026-01-01".len();
            let suffix = match (is_only_day, assumes_utc) {
                (true, _) => "T00:00:00Z",
                (false, true) => "Z",
                (false, false) => "",
            };
            DateTime::parse_rfc3339_str(text)
                .or_else(|_| DateTime::parse_rfc3339_str(format!("{text}{suffix}")))
                .ok()?
        }
        Some(_) => return None,
    };
    Some(Bson::DateTime(date))
}

#[cfg(test)]
mod tests {
    use mongodb::bson::doc;

    use super::*;

    fn parse(text: &str) -> Result<Bson> {
        let mut parser = Parser::new(text);
        let value = parser.value()?;
        parser.expect_end()?;
        Ok(value)
    }

    #[test]
    fn reads_javascript_literals() {
        let text = r#"{ // nota
            clave: 'it\'s "ñ" \u00f1\u{1F32E}\ud83c\udf2e\x41', "a.b": [1, -2.5, 3000000000, 1e3,],
            $in: /^a\/[/]b/i, /* otra */ anidado: { si: true, no: false, nada: null }, 7: `x
y`,
        }"#;
        let expected = doc! {
            "clave": "it's \"ñ\" ñ🌮🌮A",
            "a.b": [1, -2.5, 3_000_000_000_i64, 1000.0],
            "$in": Regex { pattern: "^a/[/]b".try_into().unwrap(), options: "i".try_into().unwrap() },
            "anidado": { "si": true, "no": false, "nada": null },
            "7": "x\ny",
        };
        assert_eq!(parse(text), Ok(Bson::Document(expected)));
    }

    #[test]
    fn builds_the_types_of_the_shell() {
        let id = "64b7f0c2a1b2c3d4e5f60718";
        let day = Bson::DateTime(DateTime::from_millis(1_704_067_200_000));
        let object_id = Bson::ObjectId(ObjectId::parse_str(id).unwrap());
        for (text, expected) in [
            (format!("ObjectId('{id}')"), object_id.clone()),
            (format!("{{\"$oid\": \"{id}\"}}"), object_id),
            ("ISODate('2024-01-01')".into(), day.clone()),
            ("ISODate('2024-01-01T00:00:00')".into(), day.clone()),
            ("new Date('2023-12-31T18:00:00-06:00')".into(), day.clone()),
            ("new Date(1704067200000)".into(), day.clone()),
            ("{$date: '2024-01-01T00:00:00Z'}".into(), day),
            ("NumberLong('5')".into(), Bson::Int64(5)),
            ("NumberInt(5)".into(), Bson::Int32(5)),
        ] {
            assert_eq!(parse(&text), Ok(expected), "{text}");
        }
        assert!(matches!(
            parse("NumberDecimal('1.50')"),
            Ok(Bson::Decimal128(_))
        ));
        assert!(matches!(parse("ObjectId()"), Ok(Bson::ObjectId(_))));
        assert!(matches!(parse("new Date()"), Ok(Bson::DateTime(_))));
    }

    #[test]
    fn rejects_what_it_would_have_to_guess() {
        for text in [
            "",
            "{a: b}",
            "{a: undefined}",
            "{a: 1 + 1}",
            "{a: 5-3}",
            "{a: 1 b: 2}",
            "{a: 'x}",
            "{a: 0x10}",
            "{a: `${b}`}",
            "{a: 1",
            "{...a}",
            "'\\ud83c'",
            "/a/z",
            "new Date('2024-01-01T10:00:00')",
            "new Date(2024, 0, 1)",
            "ObjectId('corto')",
            "NumberLong(1.5)",
            "1 2",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
        assert!(parse(&"[".repeat(100_000)).is_err());
        assert_eq!(
            parse("{status: \"a\"\n mensaje: \"b\"}"),
            Err(invalid_query("se esperaba «,» en «mensaje: \"b\"}»"))
        );
    }
}
