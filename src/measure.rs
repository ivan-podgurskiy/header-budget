use std::collections::HashMap;

use crate::budget::Model;
use crate::error::{InvalidField, InvalidFieldKind};
use crate::report::FieldReport;

/// Length in bytes. `usize` is at most 64 bits on every Rust target, so the
/// conversion is lossless.
pub(crate) fn len(s: &str) -> u64 {
    s.len() as u64
}

/// Bytes a field line costs beyond its name and value.
pub(crate) const fn line_overhead(model: Model) -> u64 {
    match model {
        // `name: value\r\n`
        Model::Http1 => 4,
        // RFC 9113, section 6.5.2
        Model::Http2 => 32,
    }
}

/// Numbers repeated names and turns `(lowercase name, value length)` pairs
/// into field records.
pub(crate) fn records(
    model: Model,
    fields: impl IntoIterator<Item = (String, u64)>,
) -> Vec<FieldReport> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    fields
        .into_iter()
        .map(|(name, value_bytes)| {
            let count = seen.entry(name.clone()).or_insert(0);
            let occurrence = *count;
            *count += 1;
            FieldReport::new(name, occurrence, value_bytes, model)
        })
        .collect()
}

/// Validates raw fields and reduces them to `(lowercase name, value length)`.
pub(crate) fn validate<'a>(
    fields: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<Vec<(String, u64)>, InvalidField> {
    fields
        .into_iter()
        .enumerate()
        .map(|(index, (name, value))| {
            if name.is_empty() || !name.bytes().all(is_token_byte) {
                return Err(InvalidField::new(index, InvalidFieldKind::Name));
            }
            if value.iter().any(|byte| matches!(byte, b'\r' | b'\n' | 0)) {
                return Err(InvalidField::new(index, InvalidFieldKind::Value));
            }
            Ok((name.to_ascii_lowercase(), value.len() as u64))
        })
        .collect()
}

/// RFC 9110 `tchar`.
fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}
