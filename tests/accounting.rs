use header_budget::{Budget, Context, InvalidFieldKind, Model, Report};

type Raw<'a> = (&'a str, &'a [u8]);

fn inspect(model: Model, fields: &[Raw<'_>], context: &Context) -> Report {
    Budget::new(model)
        .inspect_fields(fields.iter().copied(), context)
        .unwrap()
}

#[test]
fn http1_field_and_section() {
    let report = inspect(Model::Http1, &[("x", b"a")], &Context::default());
    let field = &report.fields()[0];
    assert_eq!(field.name(), "x");
    assert_eq!(field.name_bytes(), 1);
    assert_eq!(field.value_bytes(), 1);
    assert_eq!(field.total_bytes(), 6);
    assert_eq!(report.section_bytes(), 8);
    assert_eq!(report.model(), Model::Http1);
}

#[test]
fn http1_empty_section_is_two_bytes() {
    let report = inspect(Model::Http1, &[], &Context::default());
    assert_eq!(report.section_bytes(), 2);
    assert!(report.fields().is_empty());
}

#[test]
fn http2_field_has_32_bytes_of_overhead() {
    let report = inspect(Model::Http2, &[("x", b"a")], &Context::default());
    assert_eq!(report.fields()[0].total_bytes(), 34);
    assert_eq!(report.section_bytes(), 34);
}

#[test]
fn http2_response_adds_status() {
    let report = inspect(Model::Http2, &[], &Context::http2_response());
    assert_eq!(report.section_bytes(), 42);
    assert_eq!(report.fields()[0].name(), ":status");
}

#[test]
fn http2_request_adds_pseudo_fields() {
    let with_authority = Context::http2_request("GET", "https", Some("example.com"), "/");
    assert_eq!(
        inspect(Model::Http2, &[], &with_authority).section_bytes(),
        177
    );

    let without_authority = Context::http2_request("GET", "https", None, "/");
    let report = inspect(Model::Http2, &[], &without_authority);
    assert_eq!(report.section_bytes(), 124);
    assert!(report.fields().iter().all(|f| f.name() != ":authority"));
}

#[test]
fn http2_connect_adds_method_and_authority() {
    let report = inspect(
        Model::Http2,
        &[],
        &Context::http2_connect("example.com:443"),
    );
    assert_eq!(report.section_bytes(), 103);
    let mut names: Vec<_> = report.fields().iter().map(|f| f.name()).collect();
    names.sort_unstable();
    assert_eq!(names, [":authority", ":method"]);
}

#[test]
fn http1_request_line() {
    let context = Context::http1_request("GET", "/orders?page=2");
    let report = inspect(Model::Http1, &[], &context);
    assert_eq!(report.request_line_bytes(), Some(29));
    assert_eq!(
        inspect(Model::Http1, &[], &Context::default()).request_line_bytes(),
        None
    );
}

#[test]
fn repeated_fields_are_measured_separately() {
    let report = inspect(
        Model::Http1,
        &[("set-cookie", b"a=1"), ("set-cookie", b"b=22")],
        &Context::default(),
    );
    let fields: Vec<_> = report
        .fields()
        .iter()
        .map(|f| (f.name(), f.occurrence(), f.total_bytes()))
        .collect();
    assert_eq!(fields, [("set-cookie", 1, 18), ("set-cookie", 0, 17)]);
    assert_eq!(report.section_bytes(), 37);
}

#[test]
fn non_utf8_and_empty_values_are_counted() {
    let report = inspect(
        Model::Http1,
        &[
            ("x-bin", &[0xff, 0xfe]),
            ("x-empty", b""),
            ("x-tab", b"a\tb"),
        ],
        &Context::default(),
    );
    let value_bytes = |name| {
        report
            .fields()
            .iter()
            .find(|f| f.name() == name)
            .unwrap()
            .value_bytes()
    };
    assert_eq!(value_bytes("x-bin"), 2);
    assert_eq!(value_bytes("x-empty"), 0);
    assert_eq!(value_bytes("x-tab"), 3);
}

#[test]
fn http1_sizes_match_a_serialized_message() {
    let method = "POST";
    let target = "/v1/orders?expand=items";
    let fields = [
        ("host", "api.example.com"),
        ("cookie", "session=abc; theme=dark"),
        ("accept", "*/*"),
        ("cookie", "extra=1"),
    ];

    let request_line = format!("{method} {target} HTTP/1.1\r\n");
    let mut section = String::new();
    for (name, value) in fields {
        section.push_str(&format!("{name}: {value}\r\n"));
    }
    section.push_str("\r\n");

    let raw: Vec<Raw<'_>> = fields.iter().map(|&(n, v)| (n, v.as_bytes())).collect();
    let report = inspect(Model::Http1, &raw, &Context::http1_request(method, target));
    assert_eq!(report.section_bytes(), section.len() as u64);
    assert_eq!(report.request_line_bytes(), Some(request_line.len() as u64));
}

#[test]
fn invalid_raw_names_are_rejected() {
    for name in ["", "bad name", ":path", "x:y", "naïve", "x\r\n"] {
        let error = Budget::new(Model::Http1)
            .inspect_fields([("ok", b"1".as_slice()), (name, b"1")], &Context::default())
            .unwrap_err();
        assert_eq!(error.kind(), InvalidFieldKind::Name, "{name:?}");
        assert_eq!(error.index(), 1);
    }
}

#[test]
fn invalid_raw_values_are_rejected() {
    for value in [b"a\rb".as_slice(), b"a\nb", b"a\0b"] {
        let error = Budget::new(Model::Http2)
            .inspect_fields([("x", value)], &Context::default())
            .unwrap_err();
        assert_eq!(error.kind(), InvalidFieldKind::Value);
        assert_eq!(error.index(), 0);
    }
}

#[test]
fn raw_names_are_lowercased_and_share_occurrences() {
    let report = inspect(
        Model::Http1,
        &[("Cookie", b"a"), ("cookie", b"bb")],
        &Context::default(),
    );
    let fields: Vec<_> = report
        .fields()
        .iter()
        .map(|f| (f.name(), f.occurrence()))
        .collect();
    assert_eq!(fields, [("cookie", 1), ("cookie", 0)]);
}

#[cfg(feature = "http")]
#[test]
fn header_map_matches_raw_pairs() {
    use http::{HeaderMap, HeaderValue};

    let pairs: [Raw<'_>; 4] = [
        ("cookie", b"a=1"),
        ("accept", b"text/html"),
        ("cookie", b"b=22"),
        ("x-bin", &[0xff, 0xfe]),
    ];
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.append(name, HeaderValue::from_bytes(value).unwrap());
    }

    for model in [Model::Http1, Model::Http2] {
        let context = Context::default();
        let from_map = Budget::new(model).inspect(&headers, &context);
        let from_raw = inspect(model, &pairs, &context);
        assert_eq!(from_map.section_bytes(), from_raw.section_bytes());
        let key = |r: &Report| -> Vec<(String, usize, u64)> {
            r.fields()
                .iter()
                .map(|f| (f.name().to_owned(), f.occurrence(), f.total_bytes()))
                .collect()
        };
        assert_eq!(key(&from_map), key(&from_raw));
    }
}
