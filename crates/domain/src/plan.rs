//! What helps to plan a day. It only suggests: people change the order.

use crate::{Activity, ActivityId, Coordinate, Route};

/// A day's stops by the clock. Those without a time keep their places.
/// `None` if the day is in order.
#[must_use]
pub fn in_time_order(day: &[Activity]) -> Option<Vec<ActivityId>> {
    let mut timed: Vec<_> = day.iter().filter(|activity| activity.start.is_some()).collect();
    timed.sort_by_key(|activity| activity.start);
    let mut timed = timed.into_iter();
    let order: Vec<_> = day
        .iter()
        .map(|activity| if activity.start.is_some() { timed.next().unwrap_or(activity).id } else { activity.id })
        .collect();
    let changed = order.iter().zip(day).any(|(id, activity)| *id != activity.id);
    changed.then_some(order)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShorterOrder {
    pub order: Vec<ActivityId>,
    /// In straight lines, which roads never undercut.
    pub metres_saved: f64,
}

/// Less than this, or than a tenth of the way, isn't worth a change.
const WORTH_IT: f64 = 500.0;

/// An order of a day's stops that is clearly shorter in straight lines. The
/// first stop stays where it is, and so do those with a time or without a
/// place among themselves.
#[must_use]
pub fn shorter_order(day: &[Activity]) -> Option<ShorterOrder> {
    let before = length(&day.iter().collect::<Vec<_>>());
    let mut best: Vec<_> = day.iter().collect();
    let mut metres = before;
    let free = |activity: &Activity| activity.id != day[0].id && activity.start.is_none() && activity.place.is_some();
    // Each round takes the best single change. A day of a person has few stops.
    for _ in 0..day.len() {
        let mut better = None;
        for from in (1..best.len()).filter(|from| free(best[*from])) {
            for to in (1..best.len()).filter(|to| *to != from) {
                let mut moved = best.clone();
                let stop = moved.remove(from);
                moved.insert(to, stop);
                let mut turned = best.clone();
                let stretch = &mut turned[from.min(to)..=from.max(to)];
                let can_turn = stretch.iter().all(|activity| free(activity));
                if can_turn {
                    stretch.reverse();
                }
                for order in std::iter::once(moved).chain(can_turn.then_some(turned)) {
                    let length = length(&order);
                    if length < metres - 1.0 {
                        metres = length;
                        better = Some(order);
                    }
                }
            }
        }
        match better {
            Some(order) => best = order,
            None => break,
        }
    }
    let metres_saved = before - metres;
    (metres_saved >= WORTH_IT.max(before / 10.0))
        .then(|| ShorterOrder { order: best.into_iter().map(|activity| activity.id).collect(), metres_saved })
}

fn length(day: &[&Activity]) -> f64 {
    let places: Vec<Coordinate> = day.iter().filter_map(|activity| activity.place).collect();
    places.windows(2).map(|pair| pair[0].metres_to(pair[1])).sum()
}

/// The minutes that a route takes, as a plan counts them.
#[must_use]
pub fn minutes_of(route: &Route) -> u32 {
    (route.seconds / 60.0).ceil().clamp(1.0, 100_000.0) as u32
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;
    use crate::{PlaceKind, TripId};

    fn stop(start: Option<i8>, longitude: Option<f64>) -> Activity {
        Activity {
            id: ActivityId::generate(),
            trip: TripId::generate(),
            day: Some(date(2027, 2, 27)),
            position: 0,
            title: "Stop".into(),
            notes: String::new(),
            start: start.map(|hour| time(hour, 0, 0, 0)),
            end: None,
            travel_minutes: None,
            place: longitude.map(|longitude| Coordinate::new(15.5, longitude).unwrap()),
            estimated_cost: None,
            kind: PlaceKind::Other,
            place_name: String::new(),
            address: String::new(),
            done: false,
        }
    }

    fn ids(day: &[Activity], order: &[usize]) -> Vec<ActivityId> {
        order.iter().map(|index| day[*index].id).collect()
    }

    #[test]
    fn stops_without_a_time_keep_their_places() {
        let day = [stop(Some(15), None), stop(None, None), stop(Some(9), None), stop(Some(12), None)];
        assert_eq!(in_time_order(&day), Some(ids(&day, &[2, 1, 3, 0])));
        assert_eq!(in_time_order(&day[1..]), None);
        assert_eq!(in_time_order(&[]), None);
    }

    #[test]
    fn a_detour_is_noticed() {
        let day = [73.7, 73.9, 73.75, 73.85, 73.8].map(|longitude| stop(None, Some(longitude)));
        let shorter = shorter_order(&day).unwrap();
        assert_eq!(shorter.order, ids(&day, &[0, 2, 4, 3, 1]));
        // 0.2 + 0.15 + 0.1 + 0.05 degrees against 0.2.
        assert!((shorter.metres_saved / 1000.0 - 32.1).abs() < 0.2, "{}", shorter.metres_saved);
        assert_eq!(shorter_order(&day[..2]), None);
        assert_eq!(shorter_order(&[]), None);
    }

    #[test]
    fn a_suggestion_never_moves_what_has_a_time() {
        let mut day = vec![
            stop(None, Some(73.7)),
            stop(Some(10), Some(73.9)),
            stop(Some(12), Some(73.75)),
            stop(None, Some(73.89)),
            stop(None, None),
        ];
        let shorter = shorter_order(&day).unwrap();
        let at = |id| shorter.order.iter().position(|other| *other == id).unwrap();
        assert_eq!(at(day[0].id), 0);
        assert!(at(day[1].id) < at(day[2].id));
        assert!(at(day[3].id) < at(day[2].id));
        // With times everywhere there is nothing to suggest.
        for (hour, stop) in (8..).zip(&mut day) {
            stop.start = Some(time(hour, 0, 0, 0));
        }
        assert_eq!(shorter_order(&day), None);
    }
}
