use std::collections::HashSet;
use std::fmt::Debug;
use std::hash::Hash;

use header_budget::{
    Budget, Context, FieldReport, InvalidField, InvalidFieldKind, Limit, Missing, Model, Report,
    Status, Violation,
};

fn common<T: Debug + Clone + Eq + Hash + Send + Sync + 'static>() {}

#[test]
fn public_types_implement_common_traits() {
    common::<Budget>();
    common::<Context>();
    common::<FieldReport>();
    common::<InvalidField>();
    common::<InvalidFieldKind>();
    common::<Limit>();
    common::<Missing>();
    common::<Model>();
    common::<Report>();
    common::<Status>();
    common::<Violation>();
}

#[test]
fn invalid_field_is_a_well_behaved_error() {
    fn error<T: std::error::Error + Send + Sync + 'static>() {}
    error::<InvalidField>();
}

#[test]
fn statuses_work_as_set_members() {
    let seen: HashSet<Status> = [Status::Exceeded, Status::Exceeded, Status::Incomplete].into();
    assert_eq!(seen.len(), 2);
}
