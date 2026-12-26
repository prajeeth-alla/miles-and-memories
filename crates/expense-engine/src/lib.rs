//! Who owes what in a group that travels together.
//!
//! Amounts are whole minor units (paise, cents), never fractions. What can't
//! be divided evenly goes to the largest remainders, and between equal ones to
//! the lower participant ID, so every device finds the same shares.
//!
//! The engine knows no database, clock or currency rate. `P` is whatever
//! identifies a participant, and `C` a currency.

mod settle;
mod split;

pub use settle::{Balances, Ledger, Transfer, settle};
pub use split::{Expense, Item, Shares, Split};

/// An amount in minor units.
pub type Minor = i64;

/// A hundred percent, in the basis points of [`Split::Percent`].
pub const WHOLE: u32 = 10_000;

/// The largest amount of one expense. A ledger of a million of them still fits
/// its sums.
pub const MAX_AMOUNT: Minor = 1_000_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SplitError {
    #[error("an expense needs an amount above zero")]
    NoAmount,
    #[error("an amount can't be negative")]
    Negative,
    #[error("the amount is too large")]
    TooLarge,
    #[error("nobody shares this expense")]
    NoParticipants,
    #[error("a participant is listed twice")]
    Duplicate,
    #[error("the shares add up to {found}, not {expected}")]
    SharesDiffer { expected: Minor, found: Minor },
    #[error("the percentages add up to {found} basis points, not 10000")]
    PercentagesDiffer { found: u64 },
    #[error("the payers paid {found}, not {expected}")]
    PaymentsDiffer { expected: Minor, found: Minor },
}
