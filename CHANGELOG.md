# Changelog

This project follows [Semantic Versioning](https://semver.org/).

## 0.1.0 - unreleased

- `Budget` with limits for the request line, a single field, and the field section.
- Normalized HTTP/1.1 and uncompressed HTTP/2 size models.
- Advisory AWS Application Load Balancer presets for requests and responses.
- Input from `http::HeaderMap` (default `http` feature) or raw name/value pairs.
- `Report` with per-field sizes, violations, and an `Incomplete` status when a limit cannot be fully checked.
