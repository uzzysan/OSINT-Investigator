//! Request-parameter plumbing shared by the REST handlers: row budgets,
//! offsets and the tri-state optional field.

use serde::Deserialize;

use crate::services::Patch;

/// `limit` / `offset` as the docs' list endpoints spell them.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageParams {
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
}

impl PageParams {
    /// The row budget and skip as the service queries take them.
    pub(crate) fn page(&self) -> (Option<usize>, usize) {
        (self.limit, self.offset.unwrap_or(0))
    }
}

/// One JSON field with three states: absent (`Patch::Keep`), `null`
/// (`Patch::Clear`), a value (`Patch::Set`). `Option<T>` alone cannot say
/// "clear it" from "leave it alone", and a transport that guesses erases
/// analyst notes — see `services::Patch`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum MaybeField<T> {
    Set(T),
    Clear,
}

pub(crate) fn patch<T>(field: Option<MaybeField<T>>) -> Patch<T> {
    match field {
        None => Patch::Keep,
        Some(MaybeField::Clear) => Patch::Clear,
        Some(MaybeField::Set(value)) => Patch::Set(value),
    }
}
