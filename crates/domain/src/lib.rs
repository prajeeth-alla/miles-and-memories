//! Business types shared by the app and the backend.
//!
//! Nothing here knows about a UI framework, a database or a network, so the
//! rest of the product can be replaced around it.

mod account;
mod geo;
mod guide;
mod id;
mod money;
mod place;
mod plan;
mod route;
mod service;
mod spending;
mod track;
mod trip;

pub use account::{Account, CodeRequest, CodeSent, Email, EmailError, Refusal, Refused, SignIn, SignedIn};
pub use geo::{BoundingBox, Coordinate, GeoError};
pub use guide::{Guide, Progress, Say};
pub use id::{AccountId, ActivityId, ExpenseId, MemberId, PaymentId, PlaceId, TripId};
pub use money::{Currency, MoneyError};
pub use place::{PlaceError, PlaceKind, SavedPlace};
pub use plan::{ShorterOrder, in_time_order, minutes_of, shorter_order};
pub use route::{Route, Step, TravelMode, Turn};
pub use service::ServiceStatus;
pub use spending::{Category, Expense, ExpenseError, Payment, ledger, spent};
pub use track::{Fix, Track};
pub use trip::{Activity, Conflict, Member, Phase, Role, Trip, TripError, conflicts, name};
