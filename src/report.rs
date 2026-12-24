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
}

/// Data a configured limit needed but the [`Context`] did not supply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Missing {
    /// A request-line limit is set, but there is no HTTP/1.1 request line to
    /// measure.
    RequestLine,
    /// A field or section limit is set under [`Model::Http2`], but the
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

    /// The measured size.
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
pub struct Report {
    budget: Budget,
    status: Status,
    section_bytes: u64,
    request_line_bytes: Option<u64>,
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

    /// Every field line, largest first; ties are ordered by name, then
    /// occurrence. Under [`Model::Http2`] this includes the context's
    /// pseudo-fields.
    pub fn fields(&self) -> &[FieldReport] {
        &self.fields
    }

    /// Every exceeded limit: the request line first, then fields in the
    /// order of [`Report::fields`], then the section.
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

    let (request_line_bytes, section_framing) = match budget.model {
        Model::Http1 => (context.request_line_bytes, 2),
        Model::Http2 => {
            match &context.pseudo_fields {
                Some(pseudo) => fields.extend(pseudo.iter().map(|&(name, bytes)| {
                    FieldReport::new(name.to_owned(), 0, bytes, budget.model)
                })),
                None if budget.max_field.is_some() || budget.max_section.is_some() => {
                    missing.push(Missing::PseudoFields);
                }
                None => {}
            }
            (None, 0)
        }
    };
    if budget.max_request_line.is_some() && request_line_bytes.is_none() {
        missing.insert(0, Missing::RequestLine);
    }

    fields.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.occurrence.cmp(&b.occurrence))
    });
    let section_bytes = fields.iter().map(|f| f.total_bytes).sum::<u64>() + section_framing;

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
        fields,
        violations,
        missing,
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = match self.status {
            Status::WithinBudget => "WITHIN BUDGET",
            Status::Incomplete => "INCOMPLETE",
            Status::Exceeded => "EXCEEDED",
        };
        let model = match self.budget.model {
            Model::Http1 => "HTTP/1.1 normalized estimate",
            Model::Http2 => "HTTP/2 uncompressed estimate",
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
        for missing in &self.missing {
            let what = match missing {
                Missing::RequestLine => "request line",
                Missing::PseudoFields => "HTTP/2 pseudo-fields",
            };
            write!(f, "\nmissing: {what}")?;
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
