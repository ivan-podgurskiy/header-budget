# Security policy

## Supported versions

Only the latest released version receives security fixes.

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Report it privately through GitHub: open the
[Security tab](https://github.com/ivan-podgurskiy/header-budget/security) of
this repository and choose "Report a vulnerability".

Include the crate version, a minimal reproduction with synthetic data, and the
impact you expect.

## What counts

The main security property of this crate is that header values, request
targets, and methods never appear in reports, errors, or their `Debug` and
`Display` output. Any way to make them appear is a vulnerability.

A panic or unbounded memory use caused by input is also in scope. Note that
the crate measures what it is given and does not limit input size; callers
must bound untrusted input before inspection.
