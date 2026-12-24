use header_budget::{Budget, Context, Limit, Missing, Model, Report, Status};

type Raw<'a> = (&'a str, &'a [u8]);

fn inspect(budget: &Budget, fields: &[Raw<'_>], context: &Context) -> Report {
    budget
        .inspect_fields(fields.iter().copied(), context)
        .unwrap()
}

/// One field named `x` whose HTTP/1.1 line is `total` bytes.
fn x_line(total: usize) -> Vec<u8> {
    vec![b'a'; total - 5]
}

#[test]
fn field_limit_boundaries() {
    let budget = Budget::new(Model::Http1).max_field_bytes(100);
    for total in [99, 100] {
        let value = x_line(total);
        let report = inspect(&budget, &[("x", &value)], &Context::default());
        assert_eq!(report.status(), Status::WithinBudget, "{total}");
        assert!(report.is_within_budget());
        assert!(report.violations().is_empty());
    }

    let value = x_line(101);
    let report = inspect(&budget, &[("x", &value)], &Context::default());
    assert_eq!(report.status(), Status::Exceeded);
    assert!(!report.is_within_budget());
    let [violation] = report.violations() else {
        panic!("expected one violation")
    };
    assert_eq!(violation.limit(), Limit::Field);
    assert_eq!(violation.field().unwrap().name(), "x");
    assert_eq!(violation.actual(), 101);
    assert_eq!(violation.max(), 100);
    assert_eq!(violation.overage(), 1);
}

#[test]
fn section_limit_boundaries() {
    let budget = Budget::new(Model::Http1).max_section_bytes(100);
    for total in [97, 98] {
        let value = x_line(total);
        let report = inspect(&budget, &[("x", &value)], &Context::default());
        assert_eq!(report.status(), Status::WithinBudget, "{total}");
    }

    let value = x_line(99);
    let report = inspect(&budget, &[("x", &value)], &Context::default());
    let [violation] = report.violations() else {
        panic!("expected one violation")
    };
    assert_eq!(violation.limit(), Limit::Section);
    assert!(violation.field().is_none());
    assert_eq!(
        (violation.actual(), violation.max(), violation.overage()),
        (101, 100, 1)
    );
}

#[test]
fn request_line_limit_boundaries() {
    let budget = Budget::new(Model::Http1).max_request_line_bytes(100);
    let target = |total: usize| "/".repeat(total - 15);
    for total in [99, 100] {
        let context = Context::http1_request("GET", &target(total));
        assert_eq!(
            inspect(&budget, &[], &context).status(),
            Status::WithinBudget
        );
    }

    let context = Context::http1_request("GET", &target(101));
    let report = inspect(&budget, &[], &context);
    let [violation] = report.violations() else {
        panic!("expected one violation")
    };
    assert_eq!(violation.limit(), Limit::RequestLine);
    assert!(violation.field().is_none());
    assert_eq!(
        (violation.actual(), violation.max(), violation.overage()),
        (101, 100, 1)
    );
}

#[test]
fn unset_limits_are_not_checked() {
    let value = vec![b'a'; 1_000_000];
    let context = Context::http1_request("GET", &"/".repeat(100_000));
    let report = inspect(&Budget::new(Model::Http1), &[("x", &value)], &context);
    assert_eq!(report.status(), Status::WithinBudget);
}

#[test]
fn zero_is_a_valid_limit() {
    let report = inspect(
        &Budget::new(Model::Http1).max_field_bytes(0),
        &[],
        &Context::default(),
    );
    assert_eq!(report.status(), Status::WithinBudget);

    let report = inspect(
        &Budget::new(Model::Http1).max_section_bytes(0),
        &[],
        &Context::default(),
    );
    assert_eq!(report.status(), Status::Exceeded);
    assert_eq!(report.violations()[0].overage(), 2);

    let report = inspect(
        &Budget::new(Model::Http2).max_section_bytes(0),
        &[],
        &Context::default(),
    );
    assert_eq!(report.status(), Status::Incomplete);
    assert!(report.violations().is_empty());
}

#[test]
fn every_violation_is_reported_in_order() {
    let budget = Budget::new(Model::Http1)
        .max_request_line_bytes(10)
        .max_field_bytes(10)
        .max_section_bytes(10);
    let context = Context::http1_request("GET", "/long/enough");
    let report = inspect(
        &budget,
        &[
            ("small", b"1"),
            ("b", b"0123456789"),
            ("a", b"0123456789ab"),
        ],
        &context,
    );
    let seen: Vec<_> = report
        .violations()
        .iter()
        .map(|v| (v.limit(), v.field().map(|f| f.name())))
        .collect();
    assert_eq!(
        seen,
        [
            (Limit::RequestLine, None),
            (Limit::Field, Some("a")),
            (Limit::Field, Some("b")),
            (Limit::Section, None),
        ]
    );
}

#[test]
fn missing_request_line_is_incomplete() {
    let budget = Budget::new(Model::Http1).max_request_line_bytes(100);
    let report = inspect(&budget, &[], &Context::default());
    assert_eq!(report.status(), Status::Incomplete);
    assert!(!report.is_within_budget());
    assert_eq!(report.missing(), [Missing::RequestLine]);
}

#[test]
fn http2_without_context_is_incomplete() {
    for budget in [
        Budget::new(Model::Http2).max_field_bytes(1000),
        Budget::new(Model::Http2).max_section_bytes(1000),
    ] {
        let report = inspect(&budget, &[("x", b"a")], &Context::default());
        assert_eq!(report.status(), Status::Incomplete);
        assert_eq!(report.missing(), [Missing::PseudoFields]);
    }

    let budget = Budget::new(Model::Http2).max_section_bytes(1000);
    let report = inspect(&budget, &[("x", b"a")], &Context::http2_response());
    assert_eq!(report.status(), Status::WithinBudget);
    assert!(report.missing().is_empty());
}

#[test]
fn http2_has_no_request_line() {
    let budget = Budget::new(Model::Http2).max_request_line_bytes(100);
    let report = inspect(&budget, &[], &Context::http1_request("GET", "/"));
    assert_eq!(report.status(), Status::Incomplete);
    assert_eq!(report.missing(), [Missing::RequestLine]);
    assert_eq!(report.request_line_bytes(), None);
}

#[test]
fn exceeded_wins_over_incomplete() {
    let budget = Budget::new(Model::Http2)
        .max_request_line_bytes(100)
        .max_field_bytes(40);
    let report = inspect(&budget, &[("x", b"0123456789")], &Context::default());
    assert_eq!(report.status(), Status::Exceeded);
    assert_eq!(report.violations().len(), 1);
    assert_eq!(
        report.missing(),
        [Missing::RequestLine, Missing::PseudoFields]
    );
}

#[test]
fn no_limits_means_nothing_is_missing() {
    let report = inspect(
        &Budget::new(Model::Http2),
        &[("x", b"a")],
        &Context::default(),
    );
    assert_eq!(report.status(), Status::WithinBudget);
    assert!(report.missing().is_empty());
}

#[test]
fn http1_ignores_an_http2_context() {
    let context = Context::http2_request("GET", "https", Some("example.com"), "/");
    let report = inspect(&Budget::new(Model::Http1), &[("x", b"a")], &context);
    assert_eq!(report.section_bytes(), 8);
    assert_eq!(report.fields().len(), 1);
}

#[test]
fn a_pseudo_field_can_exceed_the_field_limit() {
    let path = "/".repeat(20_000);
    let context = Context::http2_request("GET", "https", None, &path);
    let budget = Budget::new(Model::Http2).max_field_bytes(16_384);
    let report = inspect(&budget, &[], &context);
    let [violation] = report.violations() else {
        panic!("expected one violation")
    };
    assert_eq!(violation.field().unwrap().name(), ":path");
    assert_eq!(violation.actual(), 20_037);
}

#[test]
fn fields_are_sorted_by_size_then_name_then_occurrence() {
    let fields: [Raw<'_>; 6] = [
        ("b", b"22"),
        ("c", b"1"),
        ("a", b"22"),
        ("b", b"22"),
        ("big", b"0123456789"),
        ("a", b"1"),
    ];
    let order = |report: &Report| -> Vec<(String, usize)> {
        report
            .fields()
            .iter()
            .map(|f| (f.name().to_owned(), f.occurrence()))
            .collect()
    };
    let first = inspect(&Budget::new(Model::Http1), &fields, &Context::default());
    let expected = [("big", 0), ("a", 0), ("b", 0), ("b", 1), ("a", 1), ("c", 0)]
        .map(|(name, occurrence)| (name.to_owned(), occurrence));
    assert_eq!(order(&first), expected);

    let mut reversed = fields;
    reversed.reverse();
    let second = inspect(&Budget::new(Model::Http1), &reversed, &Context::default());
    let sizes = |r: &Report| -> Vec<u64> { r.fields().iter().map(|f| f.total_bytes()).collect() };
    assert_eq!(sizes(&first), sizes(&second));
}

#[test]
fn aws_alb_request_preset() {
    let big = vec![b'a'; 70_000];
    let context = Context::http1_request("GET", &"/".repeat(20_000));
    let report = inspect(&Budget::aws_alb_request(), &[("x", &big)], &context);
    assert_eq!(report.model(), Model::Http1);
    let limits: Vec<_> = report
        .violations()
        .iter()
        .map(|v| (v.limit(), v.max()))
        .collect();
    assert_eq!(
        limits,
        [
            (Limit::RequestLine, 16_384),
            (Limit::Field, 16_384),
            (Limit::Head, 65_536),
        ]
    );

    let exact = x_line(16_384);
    let context = Context::http1_request("GET", &"/".repeat(16_384 - 15));
    let report = inspect(&Budget::aws_alb_request(), &[("x", &exact)], &context);
    assert!(report.is_within_budget(), "{report}");
}

#[test]
fn aws_alb_response_preset() {
    let big = vec![b'a'; 40_000];
    let report = inspect(
        &Budget::aws_alb_response(),
        &[("x", &big)],
        &Context::default(),
    );
    assert_eq!(report.model(), Model::Http1);
    let limits: Vec<_> = report
        .violations()
        .iter()
        .map(|v| (v.limit(), v.max()))
        .collect();
    assert_eq!(limits, [(Limit::Field, 16_384), (Limit::Section, 32_768)]);
    assert!(report.missing().is_empty());
}

#[test]
fn display_names_the_field_and_the_overage() {
    let cookie = vec![b'a'; 18_628];
    let authorization = vec![b'a'; 2_439];
    let context = Context::http1_request("GET", "/orders?page=2");
    let report = inspect(
        &Budget::aws_alb_request(),
        &[("authorization", &authorization), ("cookie", &cookie)],
        &context,
    );
    assert_eq!(
        report.to_string(),
        "EXCEEDED (HTTP/1.1 normalized estimate)\n\
         field cookie #0: 18638 B, limit 16384 B, over by 2254 B\n\
         section: 21096 B\n\
         request line: 29 B, limit 16384 B\n\
         head: 21125 B, limit 65536 B"
    );
}

#[test]
fn display_of_other_statuses() {
    let report = inspect(
        &Budget::new(Model::Http1),
        &[("x", b"a")],
        &Context::default(),
    );
    assert_eq!(
        report.to_string(),
        "WITHIN BUDGET (HTTP/1.1 normalized estimate)\nsection: 8 B"
    );

    let budget = Budget::new(Model::Http2)
        .max_request_line_bytes(10)
        .max_section_bytes(30);
    let report = inspect(&budget, &[("x", b"a")], &Context::default());
    assert_eq!(
        report.to_string(),
        "EXCEEDED (HTTP/2 uncompressed estimate)\n\
         section: 34 B, limit 30 B, over by 4 B\n\
         largest field x #0: 34 B\n\
         not checked: the request-line limit does not apply to HTTP/2\n\
         missing: HTTP/2 pseudo-fields"
    );

    let budget = Budget::new(Model::Http2).max_section_bytes(100);
    let report = inspect(&budget, &[("x", b"a")], &Context::default());
    assert_eq!(
        report.to_string(),
        "INCOMPLETE (HTTP/2 uncompressed estimate)\n\
         section: 34 B, limit 100 B\n\
         missing: HTTP/2 pseudo-fields"
    );
}

#[test]
fn head_limit_counts_request_line_and_section() {
    let budget = Budget::new(Model::Http1).max_head_bytes(100);
    // Request line `GET / HTTP/1.1\r\n` is 16 B; the section is the field line plus 2.
    let context = Context::http1_request("GET", "/");
    for total in [81, 82] {
        let value = x_line(total);
        let report = inspect(&budget, &[("x", &value)], &context);
        assert_eq!(report.status(), Status::WithinBudget, "{total}");
        assert_eq!(report.head_bytes(), Some(total as u64 + 2 + 16));
    }

    let value = x_line(83);
    let report = inspect(&budget, &[("x", &value)], &context);
    let [violation] = report.violations() else {
        panic!("expected one violation")
    };
    assert_eq!(violation.limit(), Limit::Head);
    assert!(violation.field().is_none());
    assert_eq!(
        (violation.actual(), violation.max(), violation.overage()),
        (101, 100, 1)
    );
}

#[test]
fn head_limit_needs_the_request_line() {
    let budget = Budget::new(Model::Http1)
        .max_request_line_bytes(100)
        .max_head_bytes(100);
    let report = inspect(&budget, &[("x", b"a")], &Context::default());
    assert_eq!(report.status(), Status::Incomplete);
    assert_eq!(report.missing(), [Missing::RequestLine]);
    assert_eq!(report.head_bytes(), None);

    // The section alone already proves the head is too large.
    let value = x_line(200);
    let report = inspect(&budget, &[("x", &value)], &Context::default());
    assert_eq!(report.status(), Status::Exceeded);
    assert_eq!(report.violations()[0].limit(), Limit::Head);
    assert_eq!(report.violations()[0].actual(), 202);
    assert_eq!(report.missing(), [Missing::RequestLine]);
    assert_eq!(
        report.to_string(),
        "EXCEEDED (HTTP/1.1 normalized estimate)\n\
         section: 202 B\n\
         head: at least 202 B, limit 100 B\n\
         largest field x #0: 200 B\n\
         missing: request line"
    );
}

#[test]
fn head_under_http2_is_the_field_section() {
    let budget = Budget::new(Model::Http2).max_head_bytes(50);
    let report = inspect(&budget, &[("x", b"a")], &Context::default());
    assert_eq!(report.status(), Status::Incomplete);
    assert_eq!(report.missing(), [Missing::PseudoFields]);
    assert_eq!(report.head_bytes(), None);

    let report = inspect(&budget, &[("x", b"a")], &Context::http2_response());
    assert_eq!(report.head_bytes(), Some(76));
    assert_eq!(report.violations()[0].limit(), Limit::Head);
    assert_eq!(report.violations()[0].overage(), 26);
}

#[test]
fn head_is_reported_without_a_head_limit() {
    let context = Context::http1_request("GET", "/");
    let report = inspect(&Budget::new(Model::Http1), &[("x", b"a")], &context);
    assert_eq!(report.head_bytes(), Some(24));
    assert_eq!(
        report.to_string(),
        "WITHIN BUDGET (HTTP/1.1 normalized estimate)\nsection: 8 B\nrequest line: 16 B"
    );
}

#[test]
fn aws_alb_request_counts_the_request_line_in_64k() {
    // Three fields of exactly 16 384 B: section = 49 154 B, each field within its limit.
    let value = x_line(16_384);
    let fields: [Raw<'_>; 3] = [("x", &value), ("x", &value), ("x", &value)];
    let line = |total: usize| Context::http1_request("GET", &"/".repeat(total - 15));

    let report = inspect(&Budget::aws_alb_request(), &fields, &line(16_382));
    assert_eq!(report.head_bytes(), Some(65_536));
    assert!(report.is_within_budget(), "{report}");

    let report = inspect(&Budget::aws_alb_request(), &fields, &line(16_383));
    let [violation] = report.violations() else {
        panic!("expected one violation")
    };
    assert_eq!(violation.limit(), Limit::Head);
    assert_eq!((violation.max(), violation.overage()), (65_536, 1));
}

#[test]
fn section_overflow_names_the_largest_fields() {
    let value = vec![b'a'; 15_000];
    let small = vec![b'a'; 10];
    let fields: [Raw<'_>; 5] = [
        ("c1", &value),
        ("tiny", &small),
        ("c2", &value),
        ("c3", &value),
        ("c4", &value),
    ];
    let report = inspect(&Budget::aws_alb_response(), &fields, &Context::default());
    assert_eq!(
        report.to_string(),
        "EXCEEDED (HTTP/1.1 normalized estimate)\n\
         section: 60044 B, limit 32768 B, over by 27276 B\n\
         largest field c1 #0: 15006 B\n\
         largest field c2 #0: 15006 B\n\
         largest field c3 #0: 15006 B"
    );
}

#[test]
fn largest_fields_skip_those_already_listed() {
    let big = vec![b'a'; 200];
    let budget = Budget::new(Model::Http1)
        .max_field_bytes(100)
        .max_section_bytes(100);
    let report = inspect(
        &budget,
        &[("big", &big), ("a", b"1"), ("b", b"22")],
        &Context::default(),
    );
    assert_eq!(
        report.to_string(),
        "EXCEEDED (HTTP/1.1 normalized estimate)\n\
         field big #0: 207 B, limit 100 B, over by 107 B\n\
         section: 222 B, limit 100 B, over by 122 B\n\
         largest field b #0: 7 B\n\
         largest field a #0: 6 B"
    );
}
