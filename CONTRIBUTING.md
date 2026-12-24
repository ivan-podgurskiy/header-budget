# Contributing

Bug reports and pull requests are welcome.

## Scope

header-budget measures header sizes and reports them. It does not parse HTTP,
send requests, or enforce limits on live traffic. Changes outside that scope
are unlikely to be merged, so please open an issue first.

## Before you open a pull request

Run the same checks as CI:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
RUSTDOCFLAGS="-D warnings" cargo doc --all-features --no-deps
```

The minimum supported Rust version is 1.85. CI checks it.

## Rules for changes

- Add a test that fails without your change.
- Use synthetic data in tests and examples. Never commit real tokens, cookies,
  or captured traffic.
- Reports, contexts, and errors must not store header values, request targets,
  or methods. `tests/privacy.rs` guards this.
- A new or changed provider preset needs a link to the provider's
  documentation, the date you checked it, and a statement of any assumption
  the preset makes.
- Describe user-visible changes in `CHANGELOG.md`.

## License

By contributing, you agree that your contribution is dual licensed under the
MIT license and the Apache License, Version 2.0, as described in the README.
