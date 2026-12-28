//! Business types shared by the app and the backend.
//!
//! Nothing here knows about a UI framework, a database or a network, so the
//! rest of the product can be replaced around it.

mod account;
mod document;
mod geo;
mod guide;
mod id;
mod memory;
mod money;
mod place;
mod plan;
mod route;
mod service;
mod spending;
mod track;
mod trip;

pub use account::{Account, CodeRequest, CodeSent, Email, EmailError, Refusal, Refused, SignIn, SignedIn};
pub use document::{Attachment, Document, DocumentKind, FileKind, Validity};
pub use geo::{BoundingBox, Coordinate, GeoError};
pub use guide::{Guide, Progress, Say};
pub use id::{AccountId, ActivityId, DocumentId, ExpenseId, FileId, MemberId, MemoryId, PaymentId, PlaceId, TripId};
pub use memory::{Memory, MemoryPlace, Visit, places_visited, straight_way};
pub use money::{Currency, MoneyError};
pub use place::{PlaceError, PlaceKind, SavedPlace};
pub use plan::{ShorterOrder, in_time_order, minutes_of, shorter_order};
pub use route::{Route, Step, TravelMode, Turn};
pub use service::ServiceStatus;
pub use spending::{Category, Expense, ExpenseError, Payment, ledger, spent};
pub use track::{Fix, Track};
pub use trip::{Activity, Conflict, Member, Phase, Role, Trip, TripError, conflicts, name};
