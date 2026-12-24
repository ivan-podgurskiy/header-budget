use std::fmt;

use crate::budget::{Budget, Model};
use crate::context::Context;
use crate::measure::{len, line_overhead};

/// The overall result of an inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Status {
    /// Every configured limit was checked and none was exceeded.
    WithinBudget,
    /// No limit was exceeded, but at least one configured limit could not be
    /// fully checked. See [`Report::missing`].
    Incomplete,
    /// At least one limit was exceeded. See [`Report::violations`].
    Exceeded,
}

/// The kind of limit a [`Violation`] refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Limit {
    /// The HTTP/1.1 request line.
    RequestLine,
    /// A single field line.
    Field,
    /// The whole field section.
    Section,
    /// The message head: the request line plus the field section.
    Head,
}

/// Data a configured limit needed but the [`Context`] did not supply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Missing {
    /// A request-line or head limit is set, but there is no HTTP/1.1 request
    /// line to measure. Under [`Model::Http2`] a request-line limit always
    /// reports this, because HTTP/2 has no request line.
    RequestLine,
    /// A field, section, or head limit is set under [`Model::Http2`], but the
    /// context has no pseudo-fields.
    PseudoFields,
}

/// The size of one field line. The value itself is never stored.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FieldReport {
    name: String,
    occurrence: usize,
    value_bytes: u64,
    total_bytes: u64,
}

impl FieldReport {
    pub(crate) fn new(name: String, occurrence: usize, value_bytes: u64, model: Model) -> Self {
        let total_bytes = len(&name) + value_bytes + line_overhead(model);
        Self {
            name,
            occurrence,
            value_bytes,
            total_bytes,
        }
    }

    /// The lowercase field name. Pseudo-fields start with `:`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Zero-based position among the fields with the same name, in input
    /// order.
    pub fn occurrence(&self) -> usize {
        self.occurrence
    }

    /// Length of the name.
    pub fn name_bytes(&self) -> u64 {
        len(&self.name)
    }

    /// Length of the value.
    pub fn value_bytes(&self) -> u64 {
        self.value_bytes
    }

    /// Name, value, and the model's per-line overhead.
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }
}

/// One exceeded limit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Violation {
    limit: Limit,
    field: Option<FieldReport>,
    actual: u64,
    max: u64,
}

impl Violation {
    /// Which kind of limit was exceeded.
    pub fn limit(&self) -> Limit {
        self.limit
    }

    /// The offending field, for [`Limit::Field`] violations.
    pub fn field(&self) -> Option<&FieldReport> {
        self.field.as_ref()
    }

    /// The measured size. For a [`Limit::Head`] violation found without the
    /// request line this is the field section alone, a lower bound.
    pub fn actual(&self) -> u64 {
        self.actual
    }

    /// The configured limit.
    pub fn max(&self) -> u64 {
        self.max
    }

    /// How far the measured size is over the limit. Always at least 1.
    pub fn overage(&self) -> u64 {
        self.actual - self.max
    }
}

/// The result of checking one message against a [`Budget`].
///
/// A report holds field names and sizes. It never holds field values, the
/// request target, or the method, so its `Debug` and `Display` output is
/// free of them. Field names do appear.
///
/// ```
/// use header_budget::{Budget, Context, Limit, Model, Status};
///
/// let budget = Budget::new(Model::Http1).max_field_bytes(16);
/// let fields = [
///     ("accept", b"*/*".as_slice()),
///     ("cookie", b"session=0123456789".as_slice()),
/// ];
/// let report = budget.inspect_fields(fields, &Context::default())?;
///
/// assert_eq!(report.status(), Status::Exceeded);
/// assert_eq!(report.section_bytes(), 43);
///
/// let violation = &report.violations()[0];
/// assert_eq!(violation.limit(), Limit::Field);
/// assert_eq!(violation.field().map(|field| field.name()), Some("cookie"));
/// assert_eq!((violation.actual(), violation.max(), violation.overage()), (28, 16, 12));
///
/// // Largest field first.
/// assert_eq!(report.fields()[0].name(), "cookie");
/// # Ok::<(), header_budget::InvalidField>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[must_use = "an unread report does not check anything; test `is_within_budget()`"]
pub struct Report {
    budget: Budget,
    status: Status,
    section_bytes: u64,
    request_line_bytes: Option<u64>,
    head_bytes: Option<u64>,
    fields: Vec<FieldReport>,
    violations: Vec<Violation>,
    missing: Vec<Missing>,
}

impl Report {
    /// The overall result.
    pub fn status(&self) -> Status {
        self.status
    }

    /// `true` only for [`Status::WithinBudget`]: nothing exceeded and nothing
    /// missing.
    pub fn is_within_budget(&self) -> bool {
        self.status == Status::WithinBudget
    }

    /// The model the sizes were measured with.
    pub fn model(&self) -> Model {
        self.budget.model
    }

    /// Size of the field section. Under [`Model::Http2`] without
    /// pseudo-fields in the context this covers the regular fields only.
    pub fn section_bytes(&self) -> u64 {
        self.section_bytes
    }

    /// Size of the HTTP/1.1 request line, if the context supplied one.
    /// Always `None` under [`Model::Http2`].
    pub fn request_line_bytes(&self) -> Option<u64> {
        self.request_line_bytes
    }

    /// Size of the message head, when all of it is known.
    ///
    /// Under [`Model::Http1`] this is the request line plus the field section
    /// and needs [`Context::http1_request`]. Under [`Model::Http2`] it equals
    /// [`Report::section_bytes`] and needs a context with pseudo-fields.
    pub fn head_bytes(&self) -> Option<u64> {
        self.head_bytes
    }

    /// Every field line, largest first; ties are ordered by name, then
    /// occurrence. Under [`Model::Http2`] this includes the context's
    /// pseudo-fields.
    pub fn fields(&self) -> &[FieldReport] {
        &self.fields
    }

    /// Every exceeded limit: the request line first, then fields in the
    /// order of [`Report::fields`], then the section, then the head.
    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    /// Data that configured limits needed but did not get.
    pub fn missing(&self) -> &[Missing] {
        &self.missing
    }
}

pub(crate) fn evaluate(budget: Budget, mut fields: Vec<FieldReport>, context: &Context) -> Report {
    let mut missing = Vec::new();

    let (request_line_bytes, section_framing, head_complete) = match budget.model {
        Model::Http1 => {
            let line = context.request_line_bytes;
            if line.is_none() && (budget.max_request_line.is_some() || budget.max_head.is_some()) {
                missing.push(Missing::RequestLine);
            }
            (line, 2, line.is_some())
        }
        Model::Http2 => {
            // HTTP/2 has no request line, so this limit can never be checked.
            if budget.max_request_line.is_some() {
                missing.push(Missing::RequestLine);
            }
            match &context.pseudo_fields {
                Some(pseudo) => fields.extend(pseudo.iter().map(|&(name, bytes)| {
                    FieldReport::new(name.to_owned(), 0, bytes, budget.model)
                })),
                None => {
                    let needed = budget.max_field.is_some()
                        || budget.max_section.is_some()
                        || budget.max_head.is_some();
                    if needed {
                        missing.push(Missing::PseudoFields);
                    }
                }
            }
            (None, 0, context.pseudo_fields.is_some())
        }
    };

    fields.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.occurrence.cmp(&b.occurrence))
    });
    let section_bytes = fields.iter().map(|f| f.total_bytes).sum::<u64>() + section_framing;
    // Without the request line this is a lower bound, which can still prove
    // that the head limit is exceeded.
    let head_known = section_bytes + request_line_bytes.unwrap_or(0);

    let mut violations = Vec::new();
    let mut check = |limit, field: Option<&FieldReport>, actual: u64, max: Option<u64>| {
        if let Some(max) = max.filter(|&max| actual > max) {
            violations.push(Violation {
                limit,
                field: field.cloned(),
                actual,
                max,
            });
        }
    };
    if let Some(actual) = request_line_bytes {
        check(Limit::RequestLine, None, actual, budget.max_request_line);
    }
    for field in &fields {
        check(
            Limit::Field,
            Some(field),
            field.total_bytes,
            budget.max_field,
        );
    }
    check(Limit::Section, None, section_bytes, budget.max_section);
    check(Limit::Head, None, head_known, budget.max_head);

    let status = if !violations.is_empty() {
        Status::Exceeded
    } else if !missing.is_empty() {
        Status::Incomplete
    } else {
        Status::WithinBudget
    };

    Report {
        budget,
        status,
        section_bytes,
        request_line_bytes,
        head_bytes: head_complete.then_some(head_known),
        fields,
        violations,
        missing,
    }
}

/// How many of the largest fields `Display` lists when a total is exceeded.
const LARGEST_FIELDS_SHOWN: usize = 3;

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = match self.status {
            Status::WithinBudget => "WITHIN BUDGET",
            Status::Incomplete => "INCOMPLETE",
            Status::Exceeded => "EXCEEDED",
        };
        let http2 = matches!(self.budget.model, Model::Http2);
        let model = if http2 {
            "HTTP/2 uncompressed estimate"
        } else {
            "HTTP/1.1 normalized estimate"
        };
        write!(f, "{status} ({model})")?;

        for violation in &self.violations {
            if let Some(field) = &violation.field {
                write!(f, "\nfield {} #{}: ", field.name, field.occurrence)?;
                write_size(f, violation.actual, Some(violation.max))?;
            }
        }
        f.write_str("\nsection: ")?;
        write_size(f, self.section_bytes, self.budget.max_section)?;
        if let Some(bytes) = self.request_line_bytes {
            f.write_str("\nrequest line: ")?;
            write_size(f, bytes, self.budget.max_request_line)?;
        }
        if let Some(max) = self.budget.max_head {
            match self.head_bytes {
                Some(bytes) => {
                    f.write_str("\nhead: ")?;
                    write_size(f, bytes, Some(max))?;
                }
                None => {
                    // Only a lower bound is known; show it when it already
                    // breaks the limit.
                    let head = self.violations.iter().find(|v| v.limit == Limit::Head);
                    if let Some(violation) = head {
                        write!(f, "\nhead: at least {} B, limit {max} B", violation.actual)?;
                    }
                }
            }
        }

        // A total can be exceeded by many fields that are each within the
        // field limit, so name the largest ones not already listed above.
        let total_exceeded = self
            .violations
            .iter()
            .any(|v| matches!(v.limit, Limit::Section | Limit::Head));
        if total_exceeded {
            let over_field_limit = |field: &FieldReport| {
                self.budget
                    .max_field
                    .is_some_and(|max| field.total_bytes > max)
            };
            let largest = self.fields.iter().filter(|field| !over_field_limit(field));
            for field in largest.take(LARGEST_FIELDS_SHOWN) {
                write!(
                    f,
                    "\nlargest field {} #{}: {} B",
                    field.name, field.occurrence, field.total_bytes
                )?;
            }
        }

        for missing in &self.missing {
            match missing {
                Missing::RequestLine if http2 => {
                    f.write_str("\nnot checked: the request-line limit does not apply to HTTP/2")?;
                }
                Missing::RequestLine => f.write_str("\nmissing: request line")?,
                Missing::PseudoFields => f.write_str("\nmissing: HTTP/2 pseudo-fields")?,
            }
        }
        Ok(())
    }
}

fn write_size(f: &mut fmt::Formatter<'_>, actual: u64, max: Option<u64>) -> fmt::Result {
    write!(f, "{actual} B")?;
    if let Some(max) = max {
        write!(f, ", limit {max} B")?;
        if actual > max {
            write!(f, ", over by {} B", actual - max)?;
        }
    }
    Ok(())
}
