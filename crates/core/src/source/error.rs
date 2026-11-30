//! Why a source file cannot be used: each rule broken, with its place.

use super::Kind;
use crate::language::{Language, Localized, display_in_english};
use crate::text;

/// Why a source file cannot be used. `at` is where: `source`, a flow
/// (`resolve`, `resolvers.envelope`…), a step (`sources.detail`) or a
/// route (`resolve.routes.1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not TOML, as the toml crate says, at a line when it knows it.
    Format { line: Option<usize>, message: String },
    UnknownField { at: String, field: String },
    MissingField { at: String, field: String },
    InvalidValue { at: String, field: String, detail: String },
    /// An operation this version does not have.
    UnsupportedOperation { at: String, op: String },
    /// Both or neither of the choices.
    OneOf { at: String, choices: String },
    /// A reference to nothing before it: a step not yet run, an input the
    /// flow does not have, a field a value cannot have.
    UnknownReference { at: String, reference: String },
    TypeMismatch { at: String, reference: String, expected: Kind, found: Kind },
    UnknownHeaders { at: String, name: String },
    UnknownResolver { at: String, name: String },
    UnknownRecipe { at: String, name: String },
    /// A `call` whose inputs are not the ones the recipe names.
    CallInputs { at: String, recipe: String },
    DuplicateId { at: String, id: String },
    EqualRoutes { at: String },
    /// A recipe that calls itself, through others or not.
    CallCycle { recipe: String },
    /// A regular expression that does not compile or has other than one
    /// group, as the regex crate says.
    BadPattern { at: String, detail: String },
    /// A CSS selector lol_html does not accept, as it says.
    BadSelector { at: String, detail: String },
    /// A flow whose last step cannot give what the flow must.
    WrongOutput { at: String, needed: Ending },
    /// A request in the `segment` flow, or in a recipe it calls: the flow
    /// runs for every segment, without the network.
    SegmentNetwork { at: String },
}

/// What a flow must end on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// A list of entries: `catalogue`, `sources`.
    List,
    /// A stream or a next candidate: `resolve`, the resolvers.
    Resolution,
    /// A text: `segment`.
    Text,
}

impl Error {
    pub(super) fn invalid(at: &str, field: &str, detail: &str) -> Self {
        Self::InvalidValue { at: at.into(), field: field.into(), detail: detail.into() }
    }

    /// A short name of the rule broken, as the files of
    /// config/examples/rejected are named.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Format { .. } => "format",
            Self::UnknownField { .. } => "unknown-field",
            Self::MissingField { .. } => "missing-field",
            Self::InvalidValue { .. } => "invalid-value",
            Self::UnsupportedOperation { .. } => "unsupported-operation",
            Self::OneOf { .. } => "one-of",
            Self::UnknownReference { .. } => "unknown-reference",
            Self::TypeMismatch { .. } => "type-mismatch",
            Self::UnknownHeaders { .. } => "unknown-headers",
            Self::UnknownResolver { .. } => "unknown-resolver",
            Self::UnknownRecipe { .. } => "unknown-recipe",
            Self::CallInputs { .. } => "call-inputs",
            Self::DuplicateId { .. } => "duplicate-id",
            Self::EqualRoutes { .. } => "equal-routes",
            Self::CallCycle { .. } => "call-cycle",
            Self::BadPattern { .. } => "bad-pattern",
            Self::BadSelector { .. } => "bad-selector",
            Self::WrongOutput { .. } => "wrong-output",
            Self::SegmentNetwork { .. } => "segment-network",
        }
    }
}

impl Localized for Error {
    fn text(&self, language: Language) -> String {
        match self {
            Self::Format { line: Some(line), message } => text!(language, "source-format-at-line", line = line, message = message),
            Self::Format { line: None, message } => text!(language, "source-format", message = message),
            Self::UnknownField { at, field } => text!(language, "source-unknown-field", at = at, field = field),
            Self::MissingField { at, field } => text!(language, "source-missing-field", at = at, field = field),
            Self::InvalidValue { at, field, detail } => {
                text!(language, "source-invalid-value", at = at, field = field, detail = detail)
            }
            Self::UnsupportedOperation { at, op } => text!(language, "source-unsupported-operation", at = at, op = op),
            Self::OneOf { at, choices } => text!(language, "source-one-of", at = at, choices = choices),
            Self::UnknownReference { at, reference } => {
                text!(language, "source-unknown-reference", at = at, reference = reference)
            }
            Self::TypeMismatch { at, reference, expected, found } => text!(
                language,
                "source-type-mismatch",
                at = at,
                reference = reference,
                expected = expected.name(),
                found = found.name()
            ),
            Self::UnknownHeaders { at, name } => text!(language, "source-unknown-headers", at = at, name = name),
            Self::UnknownResolver { at, name } => text!(language, "source-unknown-resolver", at = at, name = name),
            Self::UnknownRecipe { at, name } => text!(language, "source-unknown-recipe", at = at, name = name),
            Self::CallInputs { at, recipe } => text!(language, "source-call-inputs", at = at, recipe = recipe),
            Self::DuplicateId { at, id } => text!(language, "source-duplicate-id", at = at, id = id),
            Self::EqualRoutes { at } => text!(language, "source-equal-routes", at = at),
            Self::CallCycle { recipe } => text!(language, "source-call-cycle", recipe = recipe),
            Self::BadPattern { at, detail } => text!(language, "source-bad-pattern", at = at, detail = detail),
            Self::BadSelector { at, detail } => text!(language, "source-bad-selector", at = at, detail = detail),
            Self::WrongOutput { at, needed: Ending::List } => text!(language, "source-wrong-output-list", at = at),
            Self::WrongOutput { at, needed: Ending::Resolution } => text!(language, "source-wrong-output-resolution", at = at),
            Self::WrongOutput { at, needed: Ending::Text } => text!(language, "source-wrong-output-text", at = at),
            Self::SegmentNetwork { at } => text!(language, "source-segment-network", at = at),
        }
    }
}

display_in_english!(Error);
