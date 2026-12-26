use std::collections::BTreeMap;

use crate::{Minor, Shares};

/// What each participant is owed (above zero) or owes (below). The sum is zero.
pub type Balances<P> = BTreeMap<P, Minor>;

/// A payment that `from` should make to `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer<P> {
    pub from: P,
    pub to: P,
    pub amount: Minor,
}

/// Balances for each currency. They never mix: a debt in yen is settled in yen
/// unless the people involved agree on something else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ledger<P, C>(BTreeMap<C, Balances<P>>);

impl<P, C> Default for Ledger<P, C> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<P: Ord + Clone, C: Ord> Ledger<P, C> {
    /// Adds an expense with the shares that were stored with it.
    pub fn add_expense(&mut self, currency: C, payers: &[(P, Minor)], shares: &Shares<P>) {
        let balances = self.0.entry(currency).or_default();
        for (payer, amount) in payers {
            *balances.entry(payer.clone()).or_default() += amount;
        }
        for (participant, share) in shares {
            *balances.entry(participant.clone()).or_default() -= share;
        }
    }

    /// Adds money that changed hands, whether or not it settled everything.
    pub fn add_payment(&mut self, currency: C, from: P, to: P, amount: Minor) {
        let balances = self.0.entry(currency).or_default();
        *balances.entry(from).or_default() += amount;
        *balances.entry(to).or_default() -= amount;
    }

    pub fn balances(&self) -> &BTreeMap<C, Balances<P>> {
        &self.0
    }
}

/// Up to this many people the number of transfers is the smallest possible.
/// The work doubles with each more, and a larger group gets a good answer.
const EXACT_UP_TO: usize = 15;

/// The payments that bring all balances to zero.
pub fn settle<P: Ord + Clone>(balances: &Balances<P>) -> Vec<Transfer<P>> {
    let open: Vec<(P, Minor)> = balances.iter().filter(|(_, b)| **b != 0).map(|(p, b)| (p.clone(), *b)).collect();
    if open.len() > EXACT_UP_TO {
        return settle_group(open);
    }
    groups(&open).into_iter().flat_map(settle_group).collect()
}

/// Splits people into as many groups as possible that are even among
/// themselves. A group of n needs n - 1 transfers, so each group saves one.
fn groups<P: Clone>(open: &[(P, Minor)]) -> Vec<Vec<(P, Minor)>> {
    let everyone = (1_usize << open.len()) - 1;
    let mut sums = vec![0; everyone + 1];
    // The most groups that end within each set of people.
    let mut most = vec![0_u8; everyone + 1];
    for set in 1..=everyone {
        let first = set.trailing_zeros() as usize;
        sums[set] = sums[set & (set - 1)] + open[first].1;
        let best = members(set).map(|member| most[set & !(1 << member)]).max().unwrap_or(0);
        most[set] = best + u8::from(sums[set] == 0);
    }

    let mut groups = Vec::new();
    let mut set = everyone;
    while set != 0 {
        if sums[set] == 0 {
            groups.push(Vec::new());
        }
        let wanted = most[set] - u8::from(sums[set] == 0);
        let Some(member) = members(set).find(|member| most[set & !(1 << member)] == wanted) else { break };
        if let Some(group) = groups.last_mut() {
            group.push(open[member].clone());
        }
        set &= !(1 << member);
    }
    groups
}

fn members(set: usize) -> impl Iterator<Item = usize> {
    (0..usize::BITS as usize).filter(move |member| set & (1 << member) != 0)
}

/// Pays the largest debt to the largest credit until nothing is left.
fn settle_group<P: Ord + Clone>(mut open: Vec<(P, Minor)>) -> Vec<Transfer<P>> {
    let mut transfers = Vec::new();
    loop {
        open.sort_by(|(a, x), (b, y)| x.cmp(y).then_with(|| a.cmp(b)));
        let [(debtor, debt), .., (creditor, credit)] = open.as_mut_slice() else { break };
        let amount = (-*debt).min(*credit);
        if amount <= 0 {
            break;
        }
        *debt += amount;
        *credit -= amount;
        transfers.push(Transfer { from: debtor.clone(), to: creditor.clone(), amount });
        open.retain(|(_, balance)| *balance != 0);
    }
    transfers
}
