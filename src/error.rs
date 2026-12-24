use std::fmt;

/// The part of a raw field that was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InvalidFieldKind {
    /// The name is empty or contains a byte that is not an RFC 9110 token
    /// character. Pseudo-field names such as `:path` are rejected too: they
    /// come from the [`Context`](crate::Context).
    Name,
    /// The value contains CR, LF, or NUL.
    Value,
}

/// A raw field passed to [`Budget::inspect_fields`](crate::Budget::inspect_fields)
/// was not a valid HTTP field.
///
/// The error records where the field was and which part was wrong. It never
/// stores the name or the value, so it is safe to log.
///
/// ```
/// use header_budget::{Budget, Context, InvalidFieldKind, Model};
///
/// let fields = [("accept", b"*/*".as_slice()), ("bad name", b"1".as_slice())];
/// let error = Budget::new(Model::Http1)
///     .inspect_fields(fields, &Context::default())
///     .unwrap_err();
///
/// assert_eq!(error.index(), 1);
/// assert_eq!(error.kind(), InvalidFieldKind::Name);
/// assert_eq!(error.to_string(), "invalid field name at index 1");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InvalidField {
    index: usize,
    kind: InvalidFieldKind,
}

impl InvalidField {
    pub(crate) fn new(index: usize, kind: InvalidFieldKind) -> Self {
        Self { index, kind }
    }

    /// Zero-based position of the rejected field in the input.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Which part of the field was rejected.
    pub fn kind(&self) -> InvalidFieldKind {
        self.kind
    }
}

impl fmt::Display for InvalidField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let part = match self.kind {
            InvalidFieldKind::Name => "name",
            InvalidFieldKind::Value => "value",
        };
        write!(f, "invalid field {part} at index {}", self.index)
    }
}

impl std::error::Error for InvalidField {}
