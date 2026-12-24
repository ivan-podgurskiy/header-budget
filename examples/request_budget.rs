//! Check a generated request against the AWS ALB advisory preset.
//!
//! Run with `cargo run --example request_budget`.

use header_budget::{Budget, Context};
use http::{HeaderMap, HeaderValue};

fn main() {
    let mut headers = HeaderMap::new();
    headers.insert("host", HeaderValue::from_static("api.example.com"));
    headers.insert(
        "authorization",
        HeaderValue::from_static("Bearer synthetic"),
    );
    // A synthetic session cookie that has grown past 16 K.
    let cookie = format!("session={}", "a".repeat(18_000));
    headers.insert("cookie", HeaderValue::from_str(&cookie).unwrap());

    let context = Context::http1_request("GET", "/orders?page=2");
    let report = Budget::aws_alb_request().inspect(&headers, &context);

    println!("{report}");
    for violation in report.violations() {
        if let Some(field) = violation.field() {
            println!(
                "-> shrink `{}` by at least {} bytes",
                field.name(),
                violation.overage()
            );
        }
    }
}
