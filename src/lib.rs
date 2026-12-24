#![cfg_attr(feature = "http", doc = include_str!("../README.md"))]
#![cfg_attr(
    not(feature = "http"),
    doc = "Check HTTP header sizes against a budget without exposing header values.\n\nSee [`Budget`] for the entry points."
)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod budget;
mod context;
mod error;
mod measure;
mod report;

pub use budget::{Budget, Model};
pub use context::Context;
pub use error::{InvalidField, InvalidFieldKind};
pub use report::{FieldReport, Limit, Missing, Report, Status, Violation};
