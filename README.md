# header-budget

Check HTTP header sizes against proxy and load balancer limits in your tests.
When a request or response outgrows the budget, the report names the fields
responsible and the overage. Header values never appear in the output.

```rust
use header_budget::{Budget, Context};
use http::{HeaderMap, HeaderValue};

let mut headers = HeaderMap::new();
headers.insert("cookie", HeaderValue::from_static("session=abc"));

let context = Context::http1_request("GET", "/orders?page=2");
let report = Budget::aws_alb_request().inspect(&headers, &context);
assert!(report.is_within_budget(), "{report}");
```

If the cookie grows past the limit, the assertion fails with a message like
this:

```text
EXCEEDED (HTTP/1.1 normalized estimate)
field cookie #0: 18638 B, limit 16384 B, over by 2254 B
section: 21096 B
request line: 29 B, limit 16384 B
head: 21125 B, limit 65536 B
```

A pass means the message is within the modelled budget. It is not a guarantee
that a proxy will accept the message; see [Limitations](#limitations).

## Install

```toml
[dev-dependencies]
header-budget = "0.1"
```

The default `http` feature adds `Budget::inspect` for `http::HeaderMap` from
the `http` 1.x crate. Without it the crate has no dependencies:

```toml
header-budget = { version = "0.1", default-features = false }
```

The minimum supported Rust version is 1.85.

## Budgets

Set your own limits, or start from a preset:

```rust
use header_budget::{Budget, Model};

let budget = Budget::new(Model::Http1)
    .max_request_line_bytes(8 * 1024)
    .max_field_bytes(8 * 1024)
    .max_section_bytes(16 * 1024);
```

| Limit | Applies to |
|---|---|
| `max_request_line_bytes` | The HTTP/1.1 request line |
| `max_field_bytes` | Every single field line |
| `max_section_bytes` | All field lines together |
| `max_head_bytes` | The request line plus all field lines |

- A size equal to the limit passes. One byte more is a violation.
- A limit that is not set is not checked. Zero is a valid limit.
- Every violation is reported, not only the first.

### AWS Application Load Balancer presets

| Limit | `Budget::aws_alb_request()` | `Budget::aws_alb_response()` |
|---|---:|---:|
| Request line | 16 384 B | not set |
| Single field | 16 384 B | 16 384 B |
| Field section | not set | 32 768 B |
| Head (request line + field section) | 65 536 B | not set |

AWS lists 16 K for the request line, 16 K for a single header, 64 K for the
entire request header, and 32 K for the entire response header on its
[quotas page](https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-limits.html)
(checked on 2026-12-24). The presets are advisory. They rest on three
assumptions of this crate, which are not statements by AWS:

- K means 1024 bytes.
- AWS counts the way the normalized HTTP/1.1 model does.
- The 64 K for the entire request header includes the request line. AWS does
  not say. Counting it is the cautious reading: the preset may flag a request
  that AWS accepts, but it will not pass one that AWS rejects for this reason.

## How sizes are counted

All sizes are in bytes. Both models are estimates from parsed fields, not
captured wire bytes.

| Item | `Model::Http1` | `Model::Http2` |
|---|---|---|
| Field line | name + value + 4 (`name: value\r\n`) | name + value + 32 ([RFC 9113, section 6.5.2](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.5.2)) |
| Field section | all field lines + 2 | all field lines, pseudo-fields included |
| Request line | method + target + 12 (`METHOD target HTTP/1.1\r\n`) | does not exist |
| Head | request line + field section | field section |

Each value of a repeated name is a separate field line. The HTTP/2 size is the
uncompressed size, not the HPACK-compressed one.

## Context and incomplete results

A header map does not contain the request line or the HTTP/2 pseudo-fields
(`:method`, `:path`, and so on). A `Context` supplies them:

| Message | Context |
|---|---|
| HTTP/1.1 request | `Context::http1_request(method, target)` |
| HTTP/1.1 response | `Context::default()` |
| HTTP/2 request | `Context::http2_request(method, scheme, authority, path)` |
| HTTP/2 `CONNECT` | `Context::http2_connect(authority)` |
| HTTP/2 response | `Context::http2_response()` |

If a configured limit needs data the context does not have, the report is
`Status::Incomplete` and `is_within_budget()` is `false`. The crate does not
report a pass that it could not check:

```rust
use header_budget::{Budget, Context, InvalidField, Missing, Model, Status};

fn main() -> Result<(), InvalidField> {
    let budget = Budget::new(Model::Http2).max_section_bytes(8 * 1024);
    let fields = [("accept", b"*/*".as_slice())];
    let report = budget.inspect_fields(fields, &Context::default())?;

    assert_eq!(report.status(), Status::Incomplete);
    assert_eq!(report.missing(), [Missing::PseudoFields]);
    Ok(())
}
```

A violation found in the available data is still reported as
`Status::Exceeded`.

## Raw fields

`Budget::inspect_fields` takes `(&str, &[u8])` pairs, for code that does not
use the `http` crate:

```rust
use header_budget::{Budget, Context, InvalidField};

fn main() -> Result<(), InvalidField> {
    let fields = [
        ("Cookie", b"session=abc".as_slice()),
        ("Accept", b"*/*".as_slice()),
    ];
    let report = Budget::aws_alb_response().inspect_fields(fields, &Context::default())?;
    assert!(report.is_within_budget(), "{report}");
    Ok(())
}
```

Names must be valid HTTP tokens and are lowercased. Values must not contain
CR, LF, or NUL. An invalid field returns an `InvalidField` error that holds the
position of the field, not its content.

## Reading a report

- `status()` and `is_within_budget()` give the overall result.
- `violations()` lists each exceeded limit with `actual()`, `max()`, and
  `overage()`.
- `fields()` lists every field line, largest first. Ties are ordered by name,
  then by occurrence, so the output is stable.
- `section_bytes()`, `request_line_bytes()`, and `head_bytes()` give the totals.
- `missing()` lists the data that a configured limit needed.
- `Display` prints the summary shown above. When a total is exceeded, it also
  lists the three largest fields, because many medium fields can break a total
  without any of them breaking the field limit.

## Privacy

Reports, contexts, and errors store names and sizes only. Header values, the
request target, and the method are measured and dropped, so `Debug` and
`Display` output cannot contain them.

Header names do appear in reports. If your header names are sensitive, do not
log the report.

## Limitations

- The check sees the headers you give it. HTTP clients often add fields such
  as `Host`, `Content-Length`, or `User-Agent` later, and proxies add or
  rewrite fields on the way.
- The HTTP/1.1 model assumes one space after the colon and no extra
  whitespace.
- HTTP/2 clients may split a `Cookie` header into several fields, which
  changes the count.
- Provider limits are documented loosely. The presets model them; they do not
  reproduce a provider's internal accounting.
- This crate measures and reports. It does not parse HTTP, enforce limits on
  live traffic, or compute HPACK or QPACK sizes.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/ivan-podgurskiy/header-budget/blob/main/LICENSE-APACHE) or
[MIT license](https://github.com/ivan-podgurskiy/header-budget/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this crate by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions. See [CONTRIBUTING.md](https://github.com/ivan-podgurskiy/header-budget/blob/main/CONTRIBUTING.md) for how to contribute and
[SECURITY.md](https://github.com/ivan-podgurskiy/header-budget/blob/main/SECURITY.md) for how to report a vulnerability.
