# Changelog

This project follows [Semantic Versioning](https://semver.org/).

## 0.1.0 - unreleased

- `Budget` with limits for the request line, a single field, the field section, and the head (request line plus field section).
- Normalized HTTP/1.1 and uncompressed HTTP/2 size models.
- Advisory AWS Application Load Balancer presets for requests and responses. The request preset counts the request line inside the 64 K limit.
- Input from `http::HeaderMap` (default `http` feature) or raw name/value pairs.
- `Report` with per-field sizes, violations, and an `Incomplete` status when a limit cannot be fully checked.
