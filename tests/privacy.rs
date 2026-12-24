use header_budget::{Budget, Context, Model};

const SENTINEL: &str = "s3cr3t-SENTINEL";

fn assert_clean(what: &str, output: String) {
    assert!(
        !output.to_lowercase().contains(&SENTINEL.to_lowercase()),
        "{what} leaked the sentinel: {output}"
    );
}

#[test]
fn reports_and_contexts_never_contain_input_values() {
    let target = format!("/reset?token={SENTINEL}");
    let contexts = [
        Context::http1_request(SENTINEL, &target),
        Context::http2_request(SENTINEL, SENTINEL, Some(SENTINEL), &target),
        Context::http2_connect(SENTINEL),
    ];
    let budgets = [
        Budget::new(Model::Http1)
            .max_request_line_bytes(1)
            .max_field_bytes(1)
            .max_section_bytes(1)
            .max_head_bytes(1),
        Budget::new(Model::Http2)
            .max_request_line_bytes(1)
            .max_field_bytes(1)
            .max_section_bytes(1)
            .max_head_bytes(1),
    ];

    for context in &contexts {
        assert_clean("Context Debug", format!("{context:?}"));
        for budget in &budgets {
            let report = budget
                .inspect_fields(
                    [
                        ("authorization", SENTINEL.as_bytes()),
                        ("cookie", SENTINEL.as_bytes()),
                    ],
                    context,
                )
                .unwrap();
            assert!(!report.violations().is_empty());
            assert_clean("Report Debug", format!("{report:?}"));
            assert_clean("Report Display", format!("{report}"));
            assert_clean("Budget Debug", format!("{budget:?}"));
        }
    }
}

#[test]
fn errors_never_contain_the_rejected_input() {
    let bad_name = format!("{SENTINEL} name");
    let bad_value = format!("{SENTINEL}\r\n");
    let inputs: [(&str, &[u8]); 2] = [
        (bad_name.as_str(), b"ok"),
        ("x-token", bad_value.as_bytes()),
    ];
    for input in inputs {
        let error = Budget::new(Model::Http1)
            .inspect_fields([input], &Context::default())
            .unwrap_err();
        assert_clean("InvalidField Debug", format!("{error:?}"));
        assert_clean("InvalidField Display", format!("{error}"));
    }
}

#[cfg(feature = "http")]
#[test]
fn header_map_values_never_reach_the_report() {
    use http::{HeaderMap, HeaderValue};

    let mut headers = HeaderMap::new();
    headers.insert("authorization", HeaderValue::from_static(SENTINEL));
    let report = Budget::new(Model::Http1)
        .max_field_bytes(1)
        .inspect(&headers, &Context::default());
    assert_clean("Report Debug", format!("{report:?}"));
    assert_clean("Report Display", format!("{report}"));
}
