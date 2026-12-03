//! Errors of the editing commands.

use visusys_model::ModelError;

/// Why a command produced no plan.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The command is valid but would change nothing (the reason is meant
    /// for the status bar: "already aligned", "select at least two
    /// elements" …).
    #[error("nothing to do: {0}")]
    NoOp(String),
    /// The parameters or the selection are not acceptable.
    #[error("{0}")]
    Invalid(String),
    /// The model rejected an operation while applying a plan (the document
    /// is unchanged: the transaction was rolled back).
    #[error("model error: {0}")]
    Model(String),
}

impl EditError {
    /// A [`EditError::NoOp`].
    pub fn noop(s: impl Into<String>) -> Self {
        EditError::NoOp(s.into())
    }

    /// An [`EditError::Invalid`].
    pub fn invalid(s: impl Into<String>) -> Self {
        EditError::Invalid(s.into())
    }

    /// `true` for [`EditError::NoOp`].
    pub fn is_noop(&self) -> bool {
        matches!(self, EditError::NoOp(_))
    }
}

impl From<ModelError> for EditError {
    fn from(e: ModelError) -> Self {
        EditError::Model(e.to_string())
    }
}

/// Result of a command.
pub type EditResult<T> = Result<T, EditError>;
