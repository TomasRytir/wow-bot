use super::{ActionValidator, ValidationContext};
use wow_domain::*;
use wow_state::Snapshot;

pub fn finalize(
    snapshot: &Snapshot,
    context: ValidationContext,
    action: ProposedAction,
) -> ValidationOutcome {
    ActionValidator::validate(snapshot, context, action)
}
