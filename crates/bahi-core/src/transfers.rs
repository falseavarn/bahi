//! Find moves between the user's own accounts.
//!
//! A debit in one account and a credit of the same amount in another, a day or two apart, are
//! one move of money. Neither is spending or income. The caller passes only rows that no
//! merchant rule claimed, so a coincidence with a shop payment cannot pair up.

use chrono::NaiveDate;
use std::collections::HashMap;

/// Days a debit and its credit may be apart. NEFT can land the next working day.
pub const WINDOW_DAYS: i64 = 2;

#[derive(Debug, Clone, Copy)]
pub struct Leg {
    pub account: i64,
    pub date: NaiveDate,
    /// Paise. Credit positive, debit negative.
    pub amount: i64,
}

/// For each leg, whether it was paired with a leg of another account. Each leg pairs at most once.
pub fn match_own(legs: &[Leg]) -> Vec<bool> {
    let mut matched = vec![false; legs.len()];
    let mut by_amount: HashMap<i64, (Vec<usize>, Vec<usize>)> = HashMap::new();
    for (i, l) in legs.iter().enumerate().filter(|(_, l)| l.amount != 0) {
        let g = by_amount.entry(l.amount.abs()).or_default();
        if l.amount < 0 {
            g.0.push(i)
        } else {
            g.1.push(i)
        }
    }
    for (debits, credits) in by_amount.values() {
        // Closest pairs first, so a credit goes to the debit nearest to it in time.
        let mut pairs: Vec<(i64, NaiveDate, usize, usize)> = Vec::new();
        for &d in debits {
            for &c in credits
                .iter()
                .filter(|&&c| legs[c].account != legs[d].account)
            {
                let gap = (legs[c].date - legs[d].date).num_days().abs();
                if gap <= WINDOW_DAYS {
                    pairs.push((gap, legs[d].date.min(legs[c].date), d, c));
                }
            }
        }
        pairs.sort();
        for (_, _, d, c) in pairs {
            if !matched[d] && !matched[c] {
                matched[d] = true;
                matched[c] = true;
            }
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg(account: i64, day: u32, amount: i64) -> Leg {
        Leg {
            account,
            date: NaiveDate::from_ymd_opt(2026, 1, day).unwrap(),
            amount,
        }
    }

    #[test]
    fn pairs_same_amount_across_accounts_within_window() {
        let m = match_own(&[leg(1, 10, -5000), leg(2, 11, 5000), leg(2, 20, 700)]);
        assert_eq!(m, [true, true, false]);
    }

    #[test]
    fn same_account_or_too_far_apart_does_not_pair() {
        assert_eq!(
            match_own(&[leg(1, 10, -5000), leg(1, 10, 5000)]),
            [false, false]
        );
        assert_eq!(
            match_own(&[leg(1, 10, -5000), leg(2, 13, 5000)]),
            [false, false]
        );
        assert_eq!(
            match_own(&[leg(1, 10, -5000), leg(2, 12, 5000)]),
            [true, true]
        );
    }

    #[test]
    fn each_leg_pairs_once_and_closest_date_wins() {
        // Two debits of 500, one credit of 500 on the 11th: only the nearer debit pairs.
        let m = match_own(&[leg(1, 9, -500), leg(1, 10, -500), leg(2, 11, 500)]);
        assert_eq!(m, [false, true, true]);
        // Two debits and two credits pair up in date order.
        let m = match_own(&[
            leg(1, 1, -500),
            leg(1, 5, -500),
            leg(2, 1, 500),
            leg(2, 5, 500),
        ]);
        assert_eq!(m, [true, true, true, true]);
    }

    #[test]
    fn zero_amounts_are_ignored() {
        assert_eq!(match_own(&[leg(1, 1, 0), leg(2, 1, 0)]), [false, false]);
    }
}
