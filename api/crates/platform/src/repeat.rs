//! What a repeat of a request would do after the database was busy.
use serde_json::{Value, json};

/// What the person can do after a busy database refused a request. Only the
/// route knows which one is true, so it has to say it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Repeat {
    /// Nothing was saved, or sending the same request again does nothing twice:
    /// it has an `Idempotency-Key` or another ID from the client, or it sets the
    /// same values again.
    Safe,
    /// An earlier step was saved, and a repeat would do it again or be refused.
    CheckFirst,
}
impl Repeat {
    pub fn message(self) -> &'static str {
        match self {
            Self::Safe => {
                "Kamille is busy right now. Nothing was wrong with your request. Try again in a moment."
            }
            Self::CheckFirst => {
                "Kamille is busy right now, and part of this may have been saved. Check that first, before you try again."
            }
        }
    }

    /// The result of an assistant's tool. An assistant makes up a new ID for
    /// each call, unless it is told to send the same one again.
    pub fn tool(self) -> Value {
        let text = match self {
            Self::Safe => {
                "Kamille is busy right now. Nothing was wrong with your request. Try again in a moment. If the call had a clientRequestId, send the same one with the same fields."
            }
            Self::CheckFirst => {
                "Kamille is busy right now, and this may already be saved. Try again in a moment. If the call had a clientRequestId, send the same one with the same fields, so that it is not saved twice."
            }
        };
        json!({"isError":true,"content":[{"type":"text","text":text}]})
    }
}
