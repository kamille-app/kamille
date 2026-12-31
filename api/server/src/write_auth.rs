//! The account and operation that a write acts for.
use uuid::Uuid;

/// Requests take the subject from the verified session and generate the
/// operation ID locally.
/// Claim operation_id under a unique constraint in the same transaction as
/// the mutation and never apply the mutation twice for the same ID.
#[derive(Clone)]
pub struct VerifiedWrite {
    pub user_id: String,
    pub operation_id: Uuid,
}
