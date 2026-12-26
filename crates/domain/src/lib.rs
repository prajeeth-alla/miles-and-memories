//! Business types shared by the app and the backend.
//!
//! Nothing here knows about a UI framework, a database or a network, so the
//! rest of the product can be replaced around it.

mod account;
mod geo;
mod id;
mod money;
mod place;
mod service;
mod spending;
mod trip;

pub use account::{Account, CodeRequest, CodeSent, Email, EmailError, Refusal, Refused, SignIn, SignedIn};
pub use geo::{BoundingBox, Coordinate, GeoError};
pub use id::{AccountId, ActivityId, ExpenseId, MemberId, PaymentId, PlaceId, TripId};
pub use money::{Currency, MoneyError};
pub use place::{PlaceError, PlaceKind, SavedPlace};
pub use service::ServiceStatus;
pub use spending::{Category, Expense, ExpenseError, Payment, ledger, spent};
pub use trip::{Activity, Conflict, Member, Phase, Role, Trip, TripError, conflicts, name};
