//! Settling up in as few transfers as possible. Pure functions over `(user id, balance)`: no
//! database, so every rule here is tested on its own.
//!
//! People with non-zero balances can always settle in `n - 1` transfers, but often in fewer: a
//! group of them whose balances add up to zero settles among themselves. Splitting the `n` people
//! into the most such groups, `k`, gives the fewest transfers, `n - k`, because a group of `m`
//! needs `m - 1` transfers and can always do it with exactly that many. Finding the most groups
//! is NP-hard in general, so:
//!
//! 1. A creditor and a debtor with opposite balances are a group of two on their own: some best
//!    split always keeps them together, so pairing them first loses nothing.
//! 2. Up to [`EXACT_LIMIT`] people left, a dynamic program over subsets finds the most groups.
//! 3. Past that, everyone left is one group, and the plan says it is not `optimal`.
//!
//! Inside a group, the largest debtor pays the largest creditor until everyone is even.

use std::cmp::Reverse;
use std::collections::BTreeMap;

/// The most people with non-zero balances (after pairing opposites) the exact search handles:
/// `2^16` subsets, about a million steps.
pub const EXACT_LIMIT: usize = 16;

/// `from` pays `to` `amount` cents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub from: i32,
    pub to: i32,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Largest first, then by payer and payee: the same balances always give the same plan.
    pub transfers: Vec<Transfer>,
    /// Whether the transfers are certainly the fewest possible. False only when more than
    /// [`EXACT_LIMIT`] people were left after pairing opposites.
    pub optimal: bool,
}

/// The fewest transfers that bring every balance to zero. A positive balance is owed money, a
/// negative one owes it; the balances must add up to zero. A user listed twice counts once,
/// with the sum of their balances.
pub fn plan(balances: &[(i32, i64)]) -> Plan {
    let mut merged: BTreeMap<i32, i64> = BTreeMap::new();
    for &(user, balance) in balances {
        *merged.entry(user).or_default() += balance;
    }
    let mut people: Vec<(i32, i64)> = merged.into_iter().filter(|&(_, b)| b != 0).collect();
    debug_assert_eq!(
        people.iter().map(|&(_, b)| i128::from(b)).sum::<i128>(),
        0,
        "balances add up to zero"
    );

    let mut transfers = pair_opposites(&mut people);
    let optimal = people.len() <= EXACT_LIMIT;
    let groups = if optimal {
        zero_sum_groups(&people)
    } else {
        vec![people]
    };
    for group in groups {
        transfers.extend(settle(group));
    }
    transfers.sort_by_key(|t| (Reverse(t.amount), t.from, t.to));
    Plan { transfers, optimal }
}

/// Settles each creditor with the first debtor who owes exactly as much, in user id order, and
/// removes both from `people`.
fn pair_opposites(people: &mut Vec<(i32, i64)>) -> Vec<Transfer> {
    let mut transfers = Vec::new();
    let mut paired = vec![false; people.len()];
    for creditor in 0..people.len() {
        let (to, owed) = people[creditor];
        if owed <= 0 || paired[creditor] {
            continue;
        }
        let debtor = (0..people.len()).find(|&i| !paired[i] && people[i].1 == -owed);
        if let Some(debtor) = debtor {
            paired[creditor] = true;
            paired[debtor] = true;
            transfers.push(Transfer {
                from: people[debtor].0,
                to,
                amount: owed,
            });
        }
    }
    let mut index = 0;
    people.retain(|_| {
        index += 1;
        !paired[index - 1]
    });
    transfers
}

/// Splits `people` (balances adding up to zero) into the most groups that each add up to zero.
///
/// `dp[m]` is the most zero-sum groups the subset `m` splits into, counted as the most prefixes
/// of some ordering of `m` that add up to zero: `dp[m] = max over i in m of dp[m - i] + (sum(m)
/// == 0)`. Walking back from the full set, removing the lowest index that keeps the optimum, the
/// people removed between two zero-sum subsets form a group.
fn zero_sum_groups(people: &[(i32, i64)]) -> Vec<Vec<(i32, i64)>> {
    let n = people.len();
    if n == 0 {
        return Vec::new();
    }
    let full = (1usize << n) - 1;
    let mut sum = vec![0i64; full + 1];
    let mut dp = vec![0u8; full + 1];
    for mask in 1..=full {
        let low = mask.trailing_zeros() as usize;
        sum[mask] = sum[mask & (mask - 1)] + people[low].1;
        let best = (0..n)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| dp[mask ^ (1 << i)])
            .max()
            .unwrap_or(0);
        dp[mask] = best + u8::from(sum[mask] == 0);
    }

    let mut groups = Vec::new();
    let mut group = Vec::new();
    let mut mask = full;
    while mask != 0 {
        let target = dp[mask] - u8::from(sum[mask] == 0);
        let i = (0..n)
            .find(|&i| mask & (1 << i) != 0 && dp[mask ^ (1 << i)] == target)
            .expect("some person keeps the optimum");
        mask ^= 1 << i;
        group.push(people[i]);
        if sum[mask] == 0 {
            groups.push(std::mem::take(&mut group));
        }
    }
    groups
}

/// Settles a group adding up to zero: the largest debtor pays the largest creditor as much as
/// one of them can, ties to the lower user id, until everyone is even. A group that cannot be
/// split further takes exactly one transfer fewer than it has people.
fn settle(mut group: Vec<(i32, i64)>) -> Vec<Transfer> {
    let mut transfers = Vec::new();
    loop {
        let debtor = group
            .iter()
            .enumerate()
            .filter(|(_, p)| p.1 < 0)
            .min_by_key(|(_, p)| (p.1, p.0))
            .map(|(i, _)| i);
        let creditor = group
            .iter()
            .enumerate()
            .filter(|(_, p)| p.1 > 0)
            .min_by_key(|(_, p)| (Reverse(p.1), p.0))
            .map(|(i, _)| i);
        let (Some(debtor), Some(creditor)) = (debtor, creditor) else {
            return transfers;
        };
        let amount = group[creditor].1.min(-group[debtor].1);
        group[creditor].1 -= amount;
        group[debtor].1 += amount;
        transfers.push(Transfer {
            from: group[debtor].0,
            to: group[creditor].0,
            amount,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(from: i32, to: i32, amount: i64) -> Transfer {
        Transfer { from, to, amount }
    }

    /// The balances after the plan's transfers: zero for everyone, if the plan is right.
    fn apply(balances: &[(i32, i64)], plan: &Plan) -> BTreeMap<i32, i64> {
        let mut left: BTreeMap<i32, i64> = BTreeMap::new();
        for &(user, balance) in balances {
            *left.entry(user).or_default() += balance;
        }
        for transfer in &plan.transfers {
            *left.entry(transfer.from).or_default() += transfer.amount;
            *left.entry(transfer.to).or_default() -= transfer.amount;
        }
        left
    }

    fn assert_settles(balances: &[(i32, i64)], plan: &Plan) {
        assert!(
            apply(balances, plan).values().all(|&b| b == 0),
            "{balances:?} is not settled by {plan:?}"
        );
        for transfer in &plan.transfers {
            assert!(transfer.amount > 0, "{transfer:?}");
            assert_ne!(transfer.from, transfer.to, "{transfer:?}");
        }
        let nonzero = balances.iter().filter(|(_, b)| *b != 0).count();
        assert!(plan.transfers.len() <= nonzero.saturating_sub(1));
    }

    #[test]
    fn groups_that_greedy_misses_take_fewer_transfers() {
        // {1, 4, 5} and {2, 3, 6} each add up to zero, and no two balances are opposites.
        let balances = [
            (1, 700),
            (2, 600),
            (3, -500),
            (4, -400),
            (5, -300),
            (6, -100),
        ];
        let plan = plan(&balances);
        assert_eq!(
            plan.transfers,
            [t(3, 2, 500), t(4, 1, 400), t(5, 1, 300), t(6, 2, 100)]
        );
        assert!(plan.optimal);
        assert_settles(&balances, &plan);
    }

    #[test]
    fn opposites_settle_with_each_other() {
        // 3 owes exactly what 2 is owed; greedy alone would take four transfers.
        let balances = [(1, 600), (2, 500), (3, -500), (4, -400), (5, -200)];
        let plan = plan(&balances);
        assert_eq!(plan.transfers, [t(3, 2, 500), t(4, 1, 400), t(5, 1, 200)]);
        assert_settles(&balances, &plan);
    }

    #[test]
    fn opposites_pair_with_the_lowest_user_ids() {
        let plan = plan(&[(5, -100), (1, 100), (3, -100), (2, 100)]);
        assert_eq!(plan.transfers, [t(3, 1, 100), t(5, 2, 100)]);
    }

    #[test]
    fn nothing_to_settle_is_an_empty_plan() {
        for balances in [&[][..], &[(1, 0), (2, 0)][..]] {
            assert_eq!(
                plan(balances),
                Plan {
                    transfers: Vec::new(),
                    optimal: true
                }
            );
        }
    }

    #[test]
    fn a_user_listed_twice_counts_once() {
        let plan = plan(&[(1, 300), (2, -100), (2, -200)]);
        assert_eq!(plan.transfers, [t(2, 1, 300)]);
    }

    /// A small deterministic generator: the tests need varied inputs, not a dependency.
    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, bound: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % bound
        }

        /// `n` balances adding up to zero. Small multiples of 100 make zero-sum subsets and
        /// opposite pairs common, which is where the algorithm can go wrong.
        fn balances(&mut self, n: usize, first_user: i32) -> Vec<(i32, i64)> {
            let mut balances: Vec<(i32, i64)> = (0..n - 1)
                .map(|i| (first_user + i as i32, (self.below(13) as i64 - 6) * 100))
                .collect();
            let rest = -balances.iter().map(|(_, b)| b).sum::<i64>();
            balances.push((first_user + n as i32 - 1, rest));
            balances
        }
    }

    /// The most zero-sum groups, by trying every group the first person can be in.
    fn most_groups(balances: &[i64]) -> usize {
        let Some((&first, rest)) = balances.split_first() else {
            return 0;
        };
        let mut best = 0;
        for subset in 0..(1u32 << rest.len()) {
            let picked: i64 = (0..rest.len())
                .filter(|i| subset & (1 << i) != 0)
                .map(|i| rest[i])
                .sum();
            if first + picked != 0 {
                continue;
            }
            let others: Vec<i64> = (0..rest.len())
                .filter(|i| subset & (1 << i) == 0)
                .map(|i| rest[i])
                .collect();
            best = best.max(1 + most_groups(&others));
        }
        best
    }

    #[test]
    fn plans_are_as_short_as_an_exhaustive_search_finds() {
        let mut random = Lcg(7);
        for _ in 0..1_500 {
            let n = 1 + random.below(8) as usize;
            let balances = random.balances(n, 1);
            let plan = plan(&balances);
            assert_settles(&balances, &plan);

            let nonzero: Vec<i64> = balances
                .iter()
                .map(|&(_, b)| b)
                .filter(|&b| b != 0)
                .collect();
            let fewest = nonzero.len() - most_groups(&nonzero);
            assert_eq!(plan.transfers.len(), fewest, "{balances:?} gave {plan:?}");
            assert!(plan.optimal);
        }
    }

    #[test]
    fn the_order_of_the_balances_does_not_matter() {
        let mut random = Lcg(11);
        for _ in 0..300 {
            let n = 2 + random.below(12) as usize;
            let mut balances = random.balances(n, 10);
            let expected = plan(&balances);
            balances.reverse();
            assert_eq!(plan(&balances), expected);
            balances.swap(0, n / 2);
            assert_eq!(plan(&balances), expected);
        }
    }

    /// Creditors 1..=n owed 1000 + k, and debtors owing 1000 each but one, who owes the rest:
    /// no opposites to pair, and no zero-sum group smaller than everyone.
    fn no_shortcuts(creditors: i32) -> Vec<(i32, i64)> {
        let mut balances: Vec<(i32, i64)> =
            (1..=creditors).map(|k| (k, 1000 + i64::from(k))).collect();
        let owed: i64 = balances.iter().map(|(_, b)| b).sum();
        balances.extend((1..creditors).map(|k| (100 + k, -1000)));
        balances.push((200, -(owed - 1000 * i64::from(creditors - 1))));
        balances
    }

    #[test]
    fn the_exact_search_covers_its_limit() {
        let balances = no_shortcuts(8);
        assert_eq!(balances.len(), EXACT_LIMIT);
        let plan = plan(&balances);
        assert!(plan.optimal);
        assert_eq!(plan.transfers.len(), EXACT_LIMIT - 1);
        assert_settles(&balances, &plan);
    }

    #[test]
    fn past_the_limit_the_plan_is_not_claimed_optimal_but_still_settles() {
        let balances = no_shortcuts(9);
        assert!(balances.len() > EXACT_LIMIT);
        let plan = plan(&balances);
        assert!(!plan.optimal);
        assert_settles(&balances, &plan);
    }
}
