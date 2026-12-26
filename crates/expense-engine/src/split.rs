use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{MAX_AMOUNT, Minor, SplitError, WHOLE};

/// What each participant of an expense has to bear. Store it with the expense:
/// it must not change when the group does.
pub type Shares<P> = BTreeMap<P, Minor>;

/// How the price before tax and tip is divided. Only those listed take part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Split<P> {
    Equal(Vec<P>),
    /// Amounts that add up to the price.
    Amounts(Vec<(P, Minor)>),
    /// Basis points that add up to [`WHOLE`].
    Percent(Vec<(P, u32)>),
    /// Parts of any size, such as 2 : 1 : 1.
    Ratio(Vec<(P, u32)>),
    /// The lines of a receipt, which add up to the price.
    Items(Vec<Item<P>>),
}

/// A line of a receipt, shared equally by `participants`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item<P> {
    pub amount: Minor,
    pub participants: Vec<P>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expense<P> {
    /// Before tax and tip.
    pub price: Minor,
    pub tax: Minor,
    pub tip: Minor,
    /// Who paid how much of the total.
    pub payers: Vec<(P, Minor)>,
    pub split: Split<P>,
}

impl<P: Ord + Clone> Expense<P> {
    pub fn total(&self) -> Result<Minor, SplitError> {
        [self.price, self.tax, self.tip].into_iter().try_fold(0, add)
    }

    /// Checks the expense and divides it. Tax and tip follow the shares of the
    /// price: who ate more pays more of both.
    pub fn shares(&self) -> Result<Shares<P>, SplitError> {
        let total = self.total()?;
        if self.price == 0 {
            return Err(SplitError::NoAmount);
        }
        unique(self.payers.iter().map(|(payer, _)| payer))?;
        let paid = self.payers.iter().map(|(_, amount)| *amount).try_fold(0, add)?;
        if paid != total {
            return Err(SplitError::PaymentsDiffer { expected: total, found: paid });
        }

        if !matches!(self.split, Split::Amounts(_) | Split::Items(_)) {
            // At once, so that nobody bears what is left over from each of the
            // three.
            return self.split.divide(total);
        }
        let mut shares = self.split.divide(self.price)?;
        let weights: Vec<u64> = shares.values().map(|share| share.unsigned_abs()).collect();
        for (share, part) in shares.values_mut().zip(distribute(self.tax + self.tip, &weights)?) {
            *share += part;
        }
        Ok(shares)
    }
}

impl<P: Ord + Clone> Split<P> {
    fn divide(&self, amount: Minor) -> Result<Shares<P>, SplitError> {
        match self {
            Self::Equal(participants) => by_weight(amount, participants.iter().map(|p| (p, 1))),
            Self::Ratio(parts) => by_weight(amount, parts.iter().map(|(p, part)| (p, *part))),
            Self::Percent(parts) => {
                let found = parts.iter().map(|(_, points)| u64::from(*points)).sum();
                if found != u64::from(WHOLE) {
                    return Err(SplitError::PercentagesDiffer { found });
                }
                by_weight(amount, parts.iter().map(|(p, points)| (p, *points)))
            }
            Self::Amounts(amounts) => {
                unique(amounts.iter().map(|(p, _)| p))?;
                adds_up(amount, amounts.iter().map(|(_, amount)| *amount))?;
                Ok(amounts.iter().cloned().collect())
            }
            Self::Items(items) => {
                adds_up(amount, items.iter().map(|item| item.amount))?;
                let mut shares = Shares::new();
                for item in items {
                    for (p, part) in by_weight(item.amount, item.participants.iter().map(|p| (p, 1)))? {
                        *shares.entry(p).or_default() += part;
                    }
                }
                Ok(shares)
            }
        }
    }
}

fn add(sum: Minor, amount: Minor) -> Result<Minor, SplitError> {
    if amount < 0 {
        return Err(SplitError::Negative);
    }
    sum.checked_add(amount).filter(|sum| *sum <= MAX_AMOUNT).ok_or(SplitError::TooLarge)
}

fn adds_up(expected: Minor, amounts: impl Iterator<Item = Minor>) -> Result<(), SplitError> {
    let found = amounts.into_iter().try_fold(0, add)?;
    if found == expected { Ok(()) } else { Err(SplitError::SharesDiffer { expected, found }) }
}

fn unique<'a, P: Ord + 'a>(participants: impl Iterator<Item = &'a P>) -> Result<(), SplitError> {
    let mut seen = BTreeSet::new();
    for participant in participants {
        if !seen.insert(participant) {
            return Err(SplitError::Duplicate);
        }
    }
    Ok(())
}

fn by_weight<'a, P: Ord + Clone + 'a>(
    amount: Minor,
    parts: impl Iterator<Item = (&'a P, u32)> + Clone,
) -> Result<Shares<P>, SplitError> {
    unique(parts.clone().map(|(p, _)| p))?;
    // In the order of IDs, so that the order of entry changes nothing.
    let parts: BTreeMap<&P, u64> = parts.map(|(p, weight)| (p, u64::from(weight))).collect();
    let weights: Vec<u64> = parts.values().copied().collect();
    let amounts = distribute(amount, &weights)?;
    Ok(parts.into_keys().cloned().zip(amounts).collect())
}

/// Divides `amount` in proportion to `weights`, by largest remainder.
fn distribute(amount: Minor, weights: &[u64]) -> Result<Vec<Minor>, SplitError> {
    let whole: u128 = weights.iter().map(|weight| u128::from(*weight)).sum();
    if whole == 0 {
        return Err(SplitError::NoParticipants);
    }
    let exact = u128::from(amount.unsigned_abs());
    let mut parts = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    for (index, weight) in weights.iter().enumerate() {
        let product = exact * u128::from(*weight);
        // No part is larger than `amount`, which is a `Minor`.
        parts.push((product / whole) as Minor);
        remainders.push((std::cmp::Reverse(product % whole), index));
    }
    let left = amount - parts.iter().sum::<Minor>();
    remainders.sort_unstable();
    for (_, index) in remainders.into_iter().take(left.unsigned_abs() as usize) {
        parts[index] += 1;
    }
    Ok(parts)
}
