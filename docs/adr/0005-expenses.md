# 5. How expenses are divided and settled

Status: accepted, December 2026

## Decision

- Amounts are whole minor units in an `i64`, with the currency beside them. No float touches money: what a person types is read digit by digit.
- **Largest remainder.** Everyone gets their exact share rounded down. The units left over go to the largest remainders, and between equal ones to the lower member ID. Every device gets the same answer, whatever the order of entry.
- Equal, percent and parts divide the total, with tax and tip, at once. Dividing the three separately gave the same person all three leftovers. Amounts and receipt lines are given for the price, so tax and tip follow in proportion to them.
- **Shares are stored with the expense** and balances add up the stored ones. Someone who joins or leaves changes no old expense. Who is named in an expense or a payment and leaves the trip is marked as having left, not deleted.
- Each change writes the whole expense to its history in the same transaction.
- Currencies never mix. A debt in yen is settled in yen until there is a rate with a source and a date.
- **Settling:** a group of n people who are even among themselves needs n − 1 payments, so the fewest payments come from the most such groups. Up to 15 people with open balances the app finds them exactly. Above that it pays the largest debt to the largest credit, which needs n − 1 payments at most.

## Consequences

- The rounding rule is part of the data's meaning. After the first release a change of it must leave stored shares alone, and a server that checks shares must know which rule made them.
- An expense saved by hand with wrong shares is refused by `Expense::validate`.
