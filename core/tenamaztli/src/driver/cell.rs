use std::fmt::Write;

use mysql_async::Value;

/// Un `LONGTEXT` puede pesar gigabytes; la tabla solo muestra el principio.
const MAX_CELL_CHARS: usize = 2_000;
const MAX_BINARY_BYTES: usize = 32;

pub fn text_cell(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(MAX_CELL_CHARS) {
        text.truncate(end);
        text.push('…');
        text.shrink_to_fit();
    }
    text
}

/// Muestra como texto lo que sea UTF-8 y el resto en hexadecimal.
pub fn bytes_cell(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).map_or_else(|error| hex_cell(error.as_bytes()), text_cell)
}

pub fn value_cell(value: Value) -> Option<String> {
    value_text(value, bytes_cell)
}

/// El valor completo, para exportar o ver una fila entera.
pub fn full_value(value: Value) -> Option<String> {
    value_text(value, |bytes| {
        String::from_utf8(bytes).unwrap_or_else(|error| hex(error.as_bytes()))
    })
}

fn value_text(value: Value, bytes_text: fn(Vec<u8>) -> String) -> Option<String> {
    match value {
        Value::NULL => None,
        Value::Bytes(bytes) => Some(bytes_text(bytes)),
        Value::Int(number) => Some(number.to_string()),
        Value::UInt(number) => Some(number.to_string()),
        Value::Float(number) => Some(number.to_string()),
        Value::Double(number) => Some(number.to_string()),
        Value::Date(..) | Value::Time(..) => Some(value.as_sql(true).trim_matches('\'').to_owned()),
    }
}

fn hex_cell(bytes: &[u8]) -> String {
    let mut text = hex(&bytes[..bytes.len().min(MAX_BINARY_BYTES)]);
    if bytes.len() > MAX_BINARY_BYTES {
        let _ = write!(text, "… ({} bytes)", bytes.len());
    }
    text
}

fn hex(bytes: &[u8]) -> String {
    format!("0x{}", hex_bytes(bytes))
}

pub fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Escribir en un `String` no puede fallar.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_on_a_character_boundary() {
        let cell = text_cell("ñ".repeat(MAX_CELL_CHARS + 1));
        assert_eq!(cell.chars().count(), MAX_CELL_CHARS + 1);
        assert!(cell.ends_with("ñ…"));
    }

    #[test]
    fn binary_is_shown_as_hexadecimal() {
        assert_eq!(bytes_cell(vec![0xff, 0x00]), "0xff00");
        assert!(bytes_cell(vec![0xff; 40]).ends_with("… (40 bytes)"));
    }

    #[test]
    fn null_has_no_text() {
        assert_eq!(value_cell(Value::NULL), None);
        assert_eq!(
            value_cell(Value::Date(2026, 12, 28, 19, 30, 0, 0)).as_deref(),
            Some("2026-12-28 19:30:00")
        );
    }
}
