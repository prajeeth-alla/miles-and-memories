use std::collections::BTreeMap;

use jiff::civil::Date;
use mm_expense_engine::{Expense as Division, Ledger, MAX_AMOUNT, Minor, Shares, Split, SplitError};
use serde::{Deserialize, Serialize};

use crate::{Currency, ExpenseId, MemberId, PaymentId, TripError, TripId, trip};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExpenseError {
    #[error(transparent)]
    Text(#[from] TripError),
    #[error(transparent)]
    Split(#[from] SplitError),
    #[error("the stored shares don't fit the expense")]
    Shares,
    #[error("a payment goes from one member to another, and is above zero")]
    Payment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Accommodation,
    Transportation,
    Food,
    Shopping,
    Activities,
    Tickets,
    Fuel,
    Other,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Accommodation,
        Self::Transportation,
        Self::Food,
        Self::Shopping,
        Self::Activities,
        Self::Tickets,
        Self::Fuel,
        Self::Other,
    ];
}

/// Money that was spent on a trip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expense {
    pub id: ExpenseId,
    pub trip: TripId,
    pub title: String,
    pub category: Category,
    pub day: Date,
    pub currency: Currency,
    pub price: Minor,
    pub tax: Minor,
    pub tip: Minor,
    pub payers: Vec<(MemberId, Minor)>,
    pub split: Split<MemberId>,
    /// What each had to bear when the expense was saved. Balances use these
    /// and never divide again.
    pub shares: Shares<MemberId>,
    pub created_at_ms: i64,
}

impl Expense {
    fn division(&self) -> Division<MemberId> {
        Division {
            price: self.price,
            tax: self.tax,
            tip: self.tip,
            payers: self.payers.clone(),
            split: self.split.clone(),
        }
    }

    /// Divides the expense anew. Only an edit by a person may do this.
    pub fn divide(&mut self) -> Result<(), ExpenseError> {
        self.shares = self.division().shares()?;
        Ok(())
    }

    #[must_use]
    pub fn total(&self) -> Minor {
        self.shares.values().sum()
    }

    /// Only one member paid it and only they bear it.
    #[must_use]
    pub fn is_personal(&self) -> bool {
        let bearing: Vec<_> = self.shares.iter().filter(|(_, share)| **share > 0).map(|(member, _)| member).collect();
        matches!((self.payers.as_slice(), bearing.as_slice()), ([(payer, _)], [bearer]) if payer == *bearer)
    }

    pub fn validate(&self) -> Result<(), ExpenseError> {
        trip::name(&self.title)?;
        if self.division().shares()? == self.shares { Ok(()) } else { Err(ExpenseError::Shares) }
    }
}

/// Money that one member gave another, to settle all or part of a debt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payment {
    pub id: PaymentId,
    pub trip: TripId,
    pub from: MemberId,
    pub to: MemberId,
    pub currency: Currency,
    pub amount: Minor,
    pub day: Date,
    pub created_at_ms: i64,
}

impl Payment {
    pub fn validate(&self) -> Result<(), ExpenseError> {
        if self.from != self.to && (1..=MAX_AMOUNT).contains(&self.amount) {
            Ok(())
        } else {
            Err(ExpenseError::Payment)
        }
    }
}

/// Who is owed and who owes, in each currency.
#[must_use]
pub fn ledger(expenses: &[Expense], payments: &[Payment]) -> Ledger<MemberId, Currency> {
    let mut ledger = Ledger::default();
    for expense in expenses {
        ledger.add_expense(expense.currency, &expense.payers, &expense.shares);
    }
    for payment in payments {
        ledger.add_payment(payment.currency, payment.from, payment.to, payment.amount);
    }
    ledger
}

/// What a trip has cost, by currency and category. Currencies aren't added up:
/// that takes a rate, with its source and date.
#[must_use]
pub fn spent(expenses: &[Expense]) -> BTreeMap<Currency, BTreeMap<Category, Minor>> {
    let mut spent: BTreeMap<_, BTreeMap<_, Minor>> = BTreeMap::new();
    for expense in expenses {
        *spent.entry(expense.currency).or_default().entry(expense.category).or_default() += expense.total();
    }
    spent
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn dinner(payer: MemberId, others: &[MemberId], currency: &str) -> Expense {
        let mut everyone = others.to_vec();
        everyone.push(payer);
        let mut expense = Expense {
            id: ExpenseId::generate(),
            trip: TripId::generate(),
            title: "Dinner".into(),
            category: Category::Food,
            day: date(2027, 2, 27),
            currency: currency.parse().unwrap(),
            price: 90_000,
            tax: 0,
            tip: 0,
            payers: vec![(payer, 90_000)],
            split: Split::Equal(everyone),
            shares: Shares::new(),
            created_at_ms: 0,
        };
        expense.divide().unwrap();
        expense
    }

    #[test]
    fn shares_are_a_snapshot_that_must_fit() {
        let (a, b, c) = (MemberId::generate(), MemberId::generate(), MemberId::generate());
        let mut expense = dinner(a, &[b, c], "INR");
        assert_eq!(expense.validate(), Ok(()));
        assert_eq!(expense.total(), 90_000);
        // Someone who changes a share on the way to the server is found out.
        *expense.shares.get_mut(&b).unwrap() -= 1;
        assert_eq!(expense.validate(), Err(ExpenseError::Shares));
    }

    #[test]
    fn currencies_stay_apart() {
        let (a, b) = (MemberId::generate(), MemberId::generate());
        let expenses = [dinner(a, &[b], "INR"), dinner(b, &[a], "JPY")];
        let ledger = ledger(&expenses, &[]);
        assert_eq!(ledger.balances()[&"INR".parse().unwrap()][&a], 45_000);
        assert_eq!(ledger.balances()[&"JPY".parse().unwrap()][&a], -45_000);
        assert_eq!(spent(&expenses).len(), 2);
    }

    #[test]
    fn an_expense_survives_json_and_knows_when_it_is_personal() {
        let a = MemberId::generate();
        let alone = dinner(a, &[], "EUR");
        assert!(alone.is_personal());
        assert!(!dinner(a, &[MemberId::generate()], "EUR").is_personal());
        let json = serde_json::to_string(&alone).unwrap();
        assert_eq!(serde_json::from_str::<Expense>(&json).unwrap(), alone);
    }
}
