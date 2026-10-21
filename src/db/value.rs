use rusqlite::types::{ToSql, ToSqlOutput, ValueRef};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum SqlValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqlValue {
    pub fn from_ref(value: ValueRef<'_>) -> Self {
        match value {
            ValueRef::Null => Self::Null,
            ValueRef::Integer(value) => Self::Integer(value),
            ValueRef::Real(value) => Self::Real(value),
            ValueRef::Text(value) => Self::Text(String::from_utf8_lossy(value).into_owned()),
            ValueRef::Blob(value) => Self::Blob(value.to_vec()),
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "NULL",
            Self::Integer(_) => "INTEGER",
            Self::Real(_) => "REAL",
            Self::Text(_) => "TEXT",
            Self::Blob(_) => "BLOB",
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub fn preview(&self, max_chars: usize) -> String {
        match self {
            Self::Null => "NULL".to_owned(),
            Self::Integer(value) => value.to_string(),
            Self::Real(value) => value.to_string(),
            Self::Text(value) => {
                let single_line = value.replace('\n', "↵").replace('\r', "");
                truncate(&single_line, max_chars)
            }
            Self::Blob(value) => {
                if value.is_empty() {
                    "BLOB (0 B)".to_owned()
                } else {
                    let shown = value
                        .iter()
                        .take(24)
                        .map(|byte| format!("{byte:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("BLOB ({} B) {shown}", value.len())
                }
            }
        }
    }

    pub fn editor_text(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Integer(value) => value.to_string(),
            Self::Real(value) => value.to_string(),
            Self::Text(value) => value.clone(),
            Self::Blob(value) => value.iter().map(|byte| format!("{byte:02X}")).collect(),
        }
    }

    pub fn from_editor_text(kind: ValueKind, text: &str) -> Result<Self, ValueParseError> {
        match kind {
            ValueKind::Null => Ok(Self::Null),
            ValueKind::Integer => text
                .trim()
                .parse::<i64>()
                .map(Self::Integer)
                .map_err(|_| ValueParseError::Integer(text.to_owned())),
            ValueKind::Real => text
                .trim()
                .parse::<f64>()
                .map(Self::Real)
                .map_err(|_| ValueParseError::Real(text.to_owned())),
            ValueKind::Text => Ok(Self::Text(text.to_owned())),
            ValueKind::Blob => parse_hex(text).map(Self::Blob),
        }
    }

    pub fn sql_literal(&self) -> String {
        match self {
            Self::Null => "NULL".to_owned(),
            Self::Integer(value) => value.to_string(),
            Self::Real(value) => {
                if value.is_finite() {
                    value.to_string()
                } else {
                    "NULL".to_owned()
                }
            }
            Self::Text(value) => format!("'{}'", value.replace('\'', "''")),
            Self::Blob(value) => {
                let hex = value
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<String>();
                format!("X'{hex}'")
            }
        }
    }

    pub fn byte_len(&self) -> usize {
        match self {
            Self::Text(value) => value.len(),
            Self::Blob(value) => value.len(),
            _ => 0,
        }
    }
}

impl ToSql for SqlValue {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(match self {
            Self::Null => ToSqlOutput::Borrowed(ValueRef::Null),
            Self::Integer(value) => ToSqlOutput::Borrowed(ValueRef::Integer(*value)),
            Self::Real(value) => ToSqlOutput::Borrowed(ValueRef::Real(*value)),
            Self::Text(value) => ToSqlOutput::Borrowed(ValueRef::Text(value.as_bytes())),
            Self::Blob(value) => ToSqlOutput::Borrowed(ValueRef::Blob(value)),
        })
    }
}

impl fmt::Display for SqlValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.preview(120))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueKind {
    Null,
    Integer,
    Real,
    Text,
    Blob,
}

impl ValueKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Null => "NULL",
            Self::Integer => "INTEGER",
            Self::Real => "REAL",
            Self::Text => "TEXT",
            Self::Blob => "BLOB",
        }
    }

    pub fn inferred(declared_type: &str) -> Self {
        let upper = declared_type.to_ascii_uppercase();
        if upper.contains("INT") {
            Self::Integer
        } else if upper.contains("CHAR") || upper.contains("CLOB") || upper.contains("TEXT") {
            Self::Text
        } else if upper.contains("BLOB") || upper.is_empty() {
            Self::Blob
        } else if upper.contains("REAL") || upper.contains("FLOA") || upper.contains("DOUB") {
            Self::Real
        } else {
            Self::Text
        }
    }

    pub fn from_value(value: &SqlValue) -> Self {
        match value {
            SqlValue::Null => Self::Null,
            SqlValue::Integer(_) => Self::Integer,
            SqlValue::Real(_) => Self::Real,
            SqlValue::Text(_) => Self::Text,
            SqlValue::Blob(_) => Self::Blob,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ValueParseError {
    #[error("{0} is not a valid integer")]
    Integer(String),
    #[error("{0} is not a valid real number")]
    Real(String),
    #[error("BLOB must be an even number of hexadecimal characters")]
    Blob,
}

pub fn parse_hex(input: &str) -> Result<Vec<u8>, ValueParseError> {
    let cleaned = input
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>();

    if cleaned.len() % 2 != 0 {
        return Err(ValueParseError::Blob);
    }

    let mut bytes = Vec::with_capacity(cleaned.len() / 2);
    let characters = cleaned.as_bytes();
    let mut index = 0;

    while index < characters.len() {
        let pair = std::str::from_utf8(&characters[index..index + 2])
            .map_err(|_| ValueParseError::Blob)?;
        bytes.push(u8::from_str_radix(pair, 16).map_err(|_| ValueParseError::Blob)?);
        index += 2;
    }

    Ok(bytes)
}

fn truncate(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }

    let mut output = input.chars().take(max_chars).collect::<String>();
    output.push('…');
    output
}
