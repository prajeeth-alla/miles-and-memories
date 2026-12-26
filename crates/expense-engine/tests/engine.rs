#![allow(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::collections::BTreeMap;

use mm_expense_engine::{Expense, Item, Ledger, Minor, Split, SplitError, WHOLE, settle};
use proptest::prelude::*;

fn paid_by_a(price: Minor, split: Split<char>) -> Expense<char> {
    Expense { price, tax: 0, tip: 0, payers: vec![('A', price)], split }
}

fn shares(expense: &Expense<char>) -> Vec<(char, Minor)> {
    expense.shares().unwrap().into_iter().collect()
}

#[test]
fn the_example_of_four_friends() {
    let payers = [('A', 400_000), ('B', 200_000), ('C', 100_000)];
    let expense = Expense {
        price: 700_000,
        tax: 0,
        tip: 0,
        payers: payers.to_vec(),
        split: Split::Equal("ABCD".chars().collect()),
    };
    let mut ledger = Ledger::default();
    ledger.add_expense("INR", &payers, &expense.shares().unwrap());
    let balances = &ledger.balances()["INR"];
    assert_eq!(*balances, BTreeMap::from([('A', 225_000), ('B', 25_000), ('C', -75_000), ('D', -175_000)]));
    let transfers = settle(balances);
    assert_eq!(transfers.len(), 3);
    for transfer in transfers {
        ledger.add_payment("INR", transfer.from, transfer.to, transfer.amount);
    }
    assert!(ledger.balances()["INR"].values().all(|balance| *balance == 0));
}

#[test]
fn what_is_left_over_goes_by_remainder_then_by_id() {
    assert_eq!(shares(&paid_by_a(100, Split::Equal(vec!['C', 'A', 'B']))), [('A', 34), ('B', 33), ('C', 33)]);
    // 33.3 and 66.7: B has the larger remainder.
    assert_eq!(shares(&paid_by_a(100, Split::Ratio(vec![('A', 1), ('B', 2)]))), [('A', 33), ('B', 67)]);
    assert_eq!(shares(&paid_by_a(999, Split::Percent(vec![('A', 2_500), ('B', 7_500)]))), [('A', 250), ('B', 749)]);
}

#[test]
fn tax_and_tip_follow_what_each_had() {
    let split = Split::Items(vec![
        Item { amount: 300, participants: vec!['A'] },
        Item { amount: 100, participants: vec!['B'] },
        Item { amount: 200, participants: vec!['A', 'B'] },
    ]);
    let expense = Expense { price: 600, tax: 60, tip: 30, payers: vec![('B', 690)], split };
    assert_eq!(shares(&expense), [('A', 400 + 40 + 20), ('B', 200 + 20 + 10)]);
}

#[test]
fn wrong_expenses_are_refused() {
    let equal = || Split::Equal(vec!['A', 'B']);
    let error = |expense: Expense<char>| expense.shares().unwrap_err();
    assert_eq!(error(paid_by_a(0, equal())), SplitError::NoAmount);
    assert_eq!(error(paid_by_a(-5, equal())), SplitError::Negative);
    assert_eq!(error(paid_by_a(Minor::MAX, equal())), SplitError::TooLarge);
    assert_eq!(error(paid_by_a(10, Split::Equal(vec![]))), SplitError::NoParticipants);
    assert_eq!(error(paid_by_a(10, Split::Ratio(vec![('A', 0)]))), SplitError::NoParticipants);
    assert_eq!(error(paid_by_a(10, Split::Equal(vec!['A', 'A']))), SplitError::Duplicate);
    let amounts = Split::Amounts(vec![('A', 4), ('B', 5)]);
    assert_eq!(error(paid_by_a(10, amounts)), SplitError::SharesDiffer { expected: 10, found: 9 });
    assert_eq!(
        error(paid_by_a(10, Split::Percent(vec![('A', 9_999)]))),
        SplitError::PercentagesDiffer { found: 9_999 }
    );
    let short = Expense { payers: vec![('A', 9)], ..paid_by_a(10, equal()) };
    assert_eq!(error(short), SplitError::PaymentsDiffer { expected: 10, found: 9 });
}

#[test]
fn separate_circles_of_debt_stay_separate() {
    // Largest to largest would need three transfers.
    let balances = BTreeMap::from([('A', 50), ('B', -50), ('C', 40), ('D', -30), ('E', -10)]);
    assert_eq!(settle(&balances).len(), 3);
    let balances = BTreeMap::from([('A', 6), ('B', 5), ('C', 4), ('D', -9), ('E', -3), ('F', -3)]);
    // {A, E, F} and {B, C, D} are even among themselves.
    assert_eq!(settle(&balances).len(), 4);
}

fn split_of(people: u32) -> impl Strategy<Value = Split<u32>> {
    let everyone = move || 0..people;
    prop_oneof![
        Just(Split::Equal(everyone().collect())),
        prop::collection::vec(1_u32..50, people as usize)
            .prop_map(move |parts| Split::Ratio(everyone().zip(parts).collect())),
        prop::collection::vec(0..=WHOLE, people as usize - 1).prop_map(move |mut cuts| {
            cuts.extend([0, WHOLE]);
            cuts.sort_unstable();
            Split::Percent(everyone().zip(cuts.windows(2).map(|pair| pair[1] - pair[0])).collect())
        }),
    ]
}

proptest! {
    #[test]
    fn shares_always_add_up_to_the_total(
        (price, tax, tip) in (1_i64..10_000_000_000, 0_i64..1_000_000_000, 0_i64..1_000_000_000),
        split in (1_u32..20).prop_flat_map(split_of),
    ) {
        let total = price + tax + tip;
        let expense = Expense { price, tax, tip, payers: vec![(0, total)], split };
        let shares = expense.shares().unwrap();
        prop_assert_eq!(shares.values().sum::<Minor>(), total);
        prop_assert!(shares.values().all(|share| *share >= 0));
    }

    #[test]
    fn equal_shares_differ_by_one_at_most_in_any_order(
        (price, tax, tip) in (1_i64..1_000_000, 0_i64..100_000, 0_i64..100_000),
        people in Just((0..12_u32).collect::<Vec<_>>()).prop_shuffle(),
    ) {
        let payers = vec![(0, price + tax + tip)];
        let expense = |people| Expense { price, tax, tip, payers: payers.clone(), split: Split::Equal(people) };
        let shuffled = expense(people).shares().unwrap();
        prop_assert_eq!(&shuffled, &expense((0..12).collect()).shares().unwrap());
        prop_assert!(shuffled.values().max().unwrap() - shuffled.values().min().unwrap() <= 1);
    }

    #[test]
    fn settling_brings_everyone_to_zero(mut amounts in prop::collection::vec(-1_000_000_i64..1_000_000, 1..25)) {
        amounts.push(-amounts.iter().sum::<Minor>());
        let balances: BTreeMap<usize, Minor> = amounts.into_iter().enumerate().collect();
        let transfers = settle(&balances);
        let mut left = balances.clone();
        for transfer in &transfers {
            prop_assert!(transfer.amount > 0);
            *left.get_mut(&transfer.from).unwrap() += transfer.amount;
            *left.get_mut(&transfer.to).unwrap() -= transfer.amount;
        }
        prop_assert!(left.values().all(|balance| *balance == 0));
        prop_assert!(transfers.len() < balances.len());
    }
}
