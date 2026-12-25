//! Business types shared by the app and the backend.
//!
//! Nothing here knows about a UI framework, a database or a network, so the
//! rest of the product can be replaced around it.

mod geo;
mod place;
mod service;

pub use geo::{BoundingBox, Coordinate, GeoError};
pub use place::{PlaceError, PlaceId, SavedPlace};
pub use service::ServiceStatus;
