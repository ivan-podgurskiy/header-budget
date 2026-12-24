use crate::context::Context;
use crate::error::InvalidField;
use crate::measure;
use crate::report::{self, Report};

/// How header sizes are counted.
///
/// Both models are estimates computed from parsed fields, not captured wire
/// bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Model {
    /// Normalized HTTP/1.1: each field is `name: value\r\n`
    /// (name + value + 4 bytes) and the section ends with an empty line
    /// (2 bytes).
    Http1,
    /// Uncompressed HTTP/2 as defined for `SETTINGS_MAX_HEADER_LIST_SIZE` in
    /// RFC 9113, section 6.5.2: each field, pseudo-fields included, is
    /// name + value + 32 bytes. This is not the HPACK-compressed size.
    Http2,
}

/// A set of size limits and the model used to measure against them.
///
/// A limit that is not set is not checked. A budget with no limits checks
/// nothing, so every inspection is within budget.
///
/// ```
/// use header_budget::{Budget, Context, Model};
///
/// let budget = Budget::new(Model::Http1)
///     .max_field_bytes(8 * 1024)
///     .max_section_bytes(16 * 1024);
/// let report = budget.inspect_fields([("accept", b"*/*".as_slice())], &Context::default())?;
/// assert!(report.is_within_budget(), "{report}");
/// # Ok::<(), header_budget::InvalidField>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[must_use = "a budget checks nothing until it inspects headers"]
pub struct Budget {
    pub(crate) model: Model,
    pub(crate) max_request_line: Option<u64>,
    pub(crate) max_field: Option<u64>,
    pub(crate) max_section: Option<u64>,
    pub(crate) max_head: Option<u64>,
}

impl Budget {
    /// A budget with no limits set.
    pub const fn new(model: Model) -> Self {
        Self {
            model,
            max_request_line: None,
            max_field: None,
            max_section: None,
            max_head: None,
        }
    }

    /// Limits the HTTP/1.1 request line, including its CRLF.
    ///
    /// The check needs [`Context::http1_request`]. HTTP/2 has no request
    /// line, so under [`Model::Http2`] this limit cannot be checked and the
    /// result is [`Status::Incomplete`](crate::Status::Incomplete) at best.
    /// Use [`Budget::max_field_bytes`] to bound `:path` instead.
    pub const fn max_request_line_bytes(mut self, max: u64) -> Self {
        self.max_request_line = Some(max);
        self
    }

    /// Limits every single field line, framing overhead included.
    pub const fn max_field_bytes(mut self, max: u64) -> Self {
        self.max_field = Some(max);
        self
    }

    /// Limits the whole field section. The request line is not part of it.
    pub const fn max_section_bytes(mut self, max: u64) -> Self {
        self.max_section = Some(max);
        self
    }

    /// Limits the message head: the request line plus the field section.
    ///
    /// Under [`Model::Http1`] the check needs [`Context::http1_request`].
    /// Without it the result is [`Status::Incomplete`](crate::Status::Incomplete),
    /// unless the field section alone is already over the limit. A response
    /// has no request line; use [`Budget::max_section_bytes`] for it.
    ///
    /// Under [`Model::Http2`] there is no request line, so the head is the
    /// field section with its pseudo-fields.
    pub const fn max_head_bytes(mut self, max: u64) -> Self {
        self.max_head = Some(max);
        self
    }

    /// Advisory preset for requests through an AWS Application Load Balancer:
    /// request line 16 384 B, single field 16 384 B, and 65 536 B for the
    /// request line plus the field section, measured with [`Model::Http1`].
    ///
    /// Source: the "HTTP headers" table of the
    /// [ALB quotas page](https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-limits.html),
    /// which lists 16 K for the request line, 16 K for a single header, and
    /// 64 K for the entire request header; checked on 2026-12-24.
    ///
    /// Three things are this crate's assumptions, not AWS statements:
    ///
    /// - K means 1024 bytes.
    /// - AWS counts the way the normalized HTTP/1.1 model does.
    /// - The 64 K for the "entire request header" includes the request line.
    ///   AWS does not say. Counting it is the cautious reading: if AWS does
    ///   not count it, this preset can flag a request that AWS accepts, but
    ///   it will not pass one that AWS rejects for this reason.
    ///
    /// A pass means "within the modelled budget", not "AWS will accept it".
    pub const fn aws_alb_request() -> Self {
        Self::new(Model::Http1)
            .max_request_line_bytes(16 * 1024)
            .max_field_bytes(16 * 1024)
            .max_head_bytes(64 * 1024)
    }

    /// Advisory preset for responses through an AWS Application Load
    /// Balancer: single field 16 384 B, section 32 768 B, measured with
    /// [`Model::Http1`]. There is no request-line limit.
    ///
    /// The source and assumptions are those of [`Budget::aws_alb_request`];
    /// the page lists 32 K for the entire response header.
    pub const fn aws_alb_response() -> Self {
        Self::new(Model::Http1)
            .max_field_bytes(16 * 1024)
            .max_section_bytes(32 * 1024)
    }

    /// Measures a [`http::HeaderMap`] and checks it against this budget.
    ///
    /// Every value of a repeated name is a separate field line.
    #[cfg(feature = "http")]
    #[cfg_attr(docsrs, doc(cfg(feature = "http")))]
    pub fn inspect(&self, headers: &http::HeaderMap, context: &Context) -> Report {
        let fields = headers
            .iter()
            .map(|(name, value)| (name.as_str().to_owned(), value.len() as u64));
        report::evaluate(self.clone(), measure::records(self.model, fields), context)
    }

    /// Measures raw `(name, value)` pairs and checks them against this budget.
    ///
    /// Names must be valid HTTP tokens; they are lowercased, so `Cookie` and
    /// `cookie` are the same name. Values must not contain CR, LF, or NUL;
    /// any other bytes, including non-UTF-8, are counted as supplied. Do not
    /// pass pseudo-fields such as `:path`: they come from the `context`.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidField`] for the first invalid field. Nothing is
    /// measured in that case.
    pub fn inspect_fields<'a, I>(
        &self,
        fields: I,
        context: &Context,
    ) -> Result<Report, InvalidField>
    where
        I: IntoIterator<Item = (&'a str, &'a [u8])>,
    {
        let fields = measure::validate(fields)?;
        Ok(report::evaluate(
            self.clone(),
            measure::records(self.model, fields),
            context,
        ))
    }
}
