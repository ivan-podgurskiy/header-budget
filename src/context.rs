use crate::measure::len;

/// What a header map cannot tell: the request line, or the HTTP/2
/// pseudo-fields.
///
/// A context stores sizes only. The method, target, and other strings passed
/// to its constructors are measured and dropped.
///
/// The default context supplies nothing. A check that needs the missing part
/// then reports [`Status::Incomplete`](crate::Status::Incomplete) instead of
/// passing.
///
/// ```
/// use header_budget::{Budget, Context, Model, Status};
///
/// let budget = Budget::new(Model::Http2).max_section_bytes(1024);
/// let fields = [("accept", b"*/*".as_slice())];
///
/// let unknown = budget.inspect_fields(fields, &Context::default())?;
/// assert_eq!(unknown.status(), Status::Incomplete);
///
/// let context = Context::http2_request("GET", "https", Some("example.com"), "/");
/// let request = budget.inspect_fields(fields, &context)?;
/// assert_eq!(request.status(), Status::WithinBudget);
/// # Ok::<(), header_budget::InvalidField>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
#[must_use]
pub struct Context {
    pub(crate) request_line_bytes: Option<u64>,
    pub(crate) pseudo_fields: Option<Vec<(&'static str, u64)>>,
}

impl Context {
    /// An HTTP/1.1 request. The request line is measured as
    /// `METHOD target HTTP/1.1\r\n`.
    pub fn http1_request(method: &str, target: &str) -> Self {
        Self {
            request_line_bytes: Some(len(method) + len(target) + 12),
            pseudo_fields: None,
        }
    }

    /// An HTTP/2 request with `:method`, `:scheme`, `:path`, and, if given,
    /// `:authority`.
    ///
    /// For `CONNECT` use [`Context::http2_connect`]. Extended CONNECT
    /// (`:protocol`) is not supported; use the default context for it.
    pub fn http2_request(method: &str, scheme: &str, authority: Option<&str>, path: &str) -> Self {
        let mut fields = vec![(":method", len(method)), (":scheme", len(scheme))];
        if let Some(authority) = authority {
            fields.push((":authority", len(authority)));
        }
        fields.push((":path", len(path)));
        Self::http2(fields)
    }

    /// An HTTP/2 `CONNECT` request, which has only `:method` and `:authority`.
    pub fn http2_connect(authority: &str) -> Self {
        Self::http2(vec![
            (":method", len("CONNECT")),
            (":authority", len(authority)),
        ])
    }

    /// An HTTP/2 response, which has only `:status` (always three digits).
    pub fn http2_response() -> Self {
        Self::http2(vec![(":status", 3)])
    }

    fn http2(fields: Vec<(&'static str, u64)>) -> Self {
        Self {
            request_line_bytes: None,
            pseudo_fields: Some(fields),
        }
    }
}
