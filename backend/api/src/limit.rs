//! Limits how often one internet connection may try to sign in. The limits by
//! e-mail address are in `auth`, and these stop someone who tries many.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use mm_domain::{Refusal, Refused};

const WINDOW: Duration = Duration::from_secs(10 * 60);
/// A household or an office can share one address.
const REQUESTS: u32 = 30;
/// So many are kept in mind, which is a few megabytes.
const CONNECTIONS: usize = 100_000;

pub struct Limits {
    /// The proxy in front of the server says who asks. Without a proxy anyone
    /// could write that header.
    behind_proxy: bool,
    seen: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

impl Limits {
    #[must_use]
    pub fn new(behind_proxy: bool) -> Self {
        Self { behind_proxy, seen: Mutex::default() }
    }

    fn allows(&self, address: IpAddr, now: Instant) -> bool {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.len() >= CONNECTIONS {
            seen.retain(|_, (since, _)| now.duration_since(*since) < WINDOW);
        }
        if seen.len() >= CONNECTIONS && !seen.contains_key(&address) {
            return false;
        }
        let (since, count) = seen.entry(address).or_insert((now, 0));
        if now.duration_since(*since) >= WINDOW {
            (*since, *count) = (now, 0);
        }
        *count = count.saturating_add(1);
        *count <= REQUESTS
    }

    fn who(&self, request: &Request) -> Option<IpAddr> {
        let address = if self.behind_proxy {
            // The last one is the proxy's own; those before it are hearsay.
            let header = request.headers().get_all("x-forwarded-for").iter().next_back()?;
            header.to_str().ok()?.rsplit(',').next()?.trim().parse().ok()?
        } else {
            request.extensions().get::<ConnectInfo<SocketAddr>>()?.0.ip()
        };
        Some(connection(address))
    }
}

/// One IPv6 connection has a whole /64 of addresses.
fn connection(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let [a, b, c, d, ..] = address.segments();
            Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0).into()
        }
        v4 => v4,
    }
}

/// The router, with a limit on what is about signing in.
pub fn limited(router: Router, limits: Arc<Limits>) -> Router {
    router.layer(axum::middleware::from_fn_with_state(limits, check))
}

async fn check(State(limits): State<Arc<Limits>>, request: Request, next: Next) -> Response {
    if request.uri().path().starts_with("/v1/auth/") {
        // Who can't be told apart shares one limit.
        let who = limits.who(&request).unwrap_or(IpAddr::V6(Ipv6Addr::UNSPECIFIED));
        if !limits.allows(who, Instant::now()) {
            let refused = Refused { refusal: Refusal::TooManyCodes };
            return (StatusCode::TOO_MANY_REQUESTS, Json(refused)).into_response();
        }
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    #[test]
    fn each_connection_has_its_own_limit_that_ends() {
        let limits = Limits::new(false);
        let (one, other): (IpAddr, IpAddr) = ("203.0.113.1".parse().unwrap(), "203.0.113.2".parse().unwrap());
        let now = Instant::now();
        assert!((0..REQUESTS).all(|_| limits.allows(one, now)));
        assert!(!limits.allows(one, now));
        assert!(limits.allows(other, now));
        assert!(limits.allows(one, now + WINDOW));
    }

    #[test]
    fn the_header_counts_only_behind_a_proxy_and_only_its_end() {
        let mut request = Request::builder()
            .header("x-forwarded-for", "198.51.100.9, 2001:db8:1:2:3:4:5:6")
            .body(Body::empty())
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([203, 0, 113, 7], 1))));
        assert_eq!(Limits::new(true).who(&request), Some("2001:db8:1:2::".parse().unwrap()));
        assert_eq!(Limits::new(false).who(&request), Some("203.0.113.7".parse().unwrap()));
    }
}
