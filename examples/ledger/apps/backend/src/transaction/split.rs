//! Dividing an amount among the participants of a split, in whole cents. Pure functions: the
//! service checks membership, this checks the arithmetic.

use crate::common::FieldError;
use crate::entity::SplitMethod;

/// The largest weight of a `shares` split.
pub const MAX_WEIGHT: i64 = 1000;

/// One participant as the client sends it: `value` is an amount in cents for `exact`, a weight
/// for `shares`, and absent for `equal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub user_id: i32,
    pub value: Option<i64>,
}

/// One participant's share: the `value` they were given, and the cents that works out to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    pub user_id: i32,
    pub value: Option<i64>,
    pub amount: i64,
}

/// Checks a split of `amount` and works out every share, by user id. The shares always add up to
/// `amount`. Problems carry paths relative to the split (`participants[1].value`, or `` for the
/// split as a whole), in the order of the participants.
pub fn split(
    amount: i64,
    method: SplitMethod,
    parts: &[Part],
) -> Result<Vec<Share>, Vec<FieldError>> {
    let mut errors = Vec::new();
    if parts.is_empty() {
        errors.push(FieldError::new(
            "participants",
            "at least one participant is required",
        ));
    }
    for (index, part) in parts.iter().enumerate() {
        if parts[..index]
            .iter()
            .any(|earlier| earlier.user_id == part.user_id)
        {
            errors.push(FieldError::new(
                format!("participants[{index}].user_id"),
                "appears more than once",
            ));
        }
        let value = format!("participants[{index}].value");
        match (method, part.value) {
            (SplitMethod::Equal, Some(_)) => {
                errors.push(FieldError::new(value, "is not accepted by an equal split"));
            }
            (SplitMethod::Exact | SplitMethod::Shares, None) => {
                errors.push(FieldError::new(
                    value,
                    format!("is required when the method is `{}`", method.name()),
                ));
            }
            (SplitMethod::Exact, Some(cents)) if !(0..=amount).contains(&cents) => {
                errors.push(FieldError::new(
                    value,
                    format!("must be between 0 and {amount}"),
                ));
            }
            (SplitMethod::Shares, Some(weight)) if !(1..=MAX_WEIGHT).contains(&weight) => {
                errors.push(FieldError::new(
                    value,
                    format!("must be between 1 and {MAX_WEIGHT}"),
                ));
            }
            _ => {}
        }
    }
    if method == SplitMethod::Exact && parts.iter().all(|part| part.value.is_some()) {
        let total: i128 = parts
            .iter()
            .filter_map(|part| part.value)
            .map(i128::from)
            .sum();
        if total != i128::from(amount) {
            errors.insert(
                0,
                FieldError::new("", format!("the amounts add up to {total}, not {amount}")),
            );
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let mut parts = parts.to_vec();
    parts.sort_by_key(|part| part.user_id);
    let amounts = match method {
        SplitMethod::Exact => parts.iter().map(|part| part.value.unwrap_or(0)).collect(),
        SplitMethod::Equal => allocate(amount, &vec![1; parts.len()]),
        SplitMethod::Shares => {
            let weights: Vec<i64> = parts.iter().map(|part| part.value.unwrap_or(1)).collect();
            allocate(amount, &weights)
        }
    };
    Ok(parts
        .iter()
        .zip(amounts)
        .map(|(part, amount)| Share {
            user_id: part.user_id,
            value: part.value,
            amount,
        })
        .collect())
}

/// Divides `amount` in proportion to `weights` with the largest remainder method: everyone gets
/// the floor of their exact share, and the cents left over (fewer than there are weights) go one
/// each to the largest remainders, the earlier position first on a tie. The caller orders the
/// weights by user id, which makes the earlier position the lower user id.
///
/// The products go through `i128`: 100,000,000,000 cents times a weight of 1,000 is past what an
/// `i64` sum of several of them could hold.
fn allocate(amount: i64, weights: &[i64]) -> Vec<i64> {
    let total: i128 = weights.iter().copied().map(i128::from).sum();
    if total == 0 {
        return vec![0; weights.len()];
    }
    let exact: Vec<i128> = weights
        .iter()
        .map(|&weight| i128::from(amount) * i128::from(weight))
        .collect();
    let mut amounts: Vec<i64> = exact
        .iter()
        .map(|product| (product / total) as i64)
        .collect();
    let left = amount - amounts.iter().sum::<i64>();

    let mut order: Vec<usize> = (0..weights.len()).collect();
    // Stable: equal remainders keep their positions.
    order.sort_by_key(|&index| std::cmp::Reverse(exact[index] % total));
    for &index in order.iter().take(left as usize) {
        amounts[index] += 1;
    }
    amounts
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        valid: Vec<Valid>,
        invalid: Vec<Invalid>,
    }

    #[derive(Deserialize)]
    struct Valid {
        name: String,
        amount: i64,
        method: SplitMethod,
        participants: Vec<Participant>,
        shares: Vec<(i32, i64)>,
    }

    #[derive(Deserialize)]
    struct Invalid {
        name: String,
        amount: i64,
        method: SplitMethod,
        participants: Vec<Participant>,
        errors: Vec<String>,
    }

    #[derive(Clone, Copy, Deserialize)]
    struct Participant {
        user_id: i32,
        value: Option<i64>,
    }

    fn parts(participants: &[Participant]) -> Vec<Part> {
        participants
            .iter()
            .map(|p| Part {
                user_id: p.user_id,
                value: p.value,
            })
            .collect()
    }

    /// The vectors the front end's preview is tested against too, so both sides round alike.
    fn cases() -> Cases {
        serde_json::from_str(include_str!("../../../../split-cases.json")).unwrap()
    }

    #[test]
    fn the_shared_vectors_split_as_documented() {
        for case in cases().valid {
            let shares = split(case.amount, case.method, &parts(&case.participants))
                .unwrap_or_else(|errors| panic!("{}: {errors:?}", case.name));
            let got: Vec<(i32, i64)> = shares.iter().map(|s| (s.user_id, s.amount)).collect();
            assert_eq!(got, case.shares, "{}", case.name);
        }
    }

    #[test]
    fn the_shared_invalid_vectors_fail_where_documented() {
        for case in cases().invalid {
            let errors = split(case.amount, case.method, &parts(&case.participants))
                .err()
                .unwrap_or_else(|| panic!("{} was accepted", case.name));
            let paths: Vec<&str> = errors.iter().map(|e| e.path.as_str()).collect();
            assert_eq!(paths, case.errors, "{}", case.name);
        }
    }

    #[test]
    fn shares_keep_the_values_they_were_given() {
        let shares = split(
            10,
            SplitMethod::Shares,
            &[
                Part {
                    user_id: 2,
                    value: Some(1),
                },
                Part {
                    user_id: 1,
                    value: Some(3),
                },
            ],
        )
        .unwrap();
        assert_eq!(
            shares,
            [
                Share {
                    user_id: 1,
                    value: Some(3),
                    amount: 8
                },
                Share {
                    user_id: 2,
                    value: Some(1),
                    amount: 2
                },
            ]
        );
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
    }

    #[test]
    fn shares_always_add_up_and_ignore_the_order_of_participants() {
        let mut random = Lcg(42);
        for _ in 0..2_000 {
            let amount = 1 + random.below(100_000_000_000) as i64;
            let count = 1 + random.below(50) as usize;
            let method = [SplitMethod::Equal, SplitMethod::Shares][random.below(2) as usize];
            let mut parts: Vec<Part> = (0..count)
                .map(|index| Part {
                    user_id: index as i32 * 3 + 1,
                    value: (method == SplitMethod::Shares)
                        .then(|| 1 + random.below(MAX_WEIGHT as u64) as i64),
                })
                .collect();
            let shares = split(amount, method, &parts).unwrap();
            assert_eq!(shares.iter().map(|s| s.amount).sum::<i64>(), amount);
            assert!(shares.iter().all(|s| s.amount >= 0));
            assert!(shares.windows(2).all(|w| w[0].user_id < w[1].user_id));

            parts.reverse();
            assert_eq!(
                split(amount, method, &parts).unwrap(),
                shares,
                "order matters not"
            );
        }
    }

    #[test]
    fn the_largest_split_does_not_overflow() {
        let parts: Vec<Part> = (1..=50)
            .map(|user_id| Part {
                user_id,
                value: Some(MAX_WEIGHT),
            })
            .collect();
        let shares = split(100_000_000_000, SplitMethod::Shares, &parts).unwrap();
        assert!(shares.iter().all(|s| s.amount == 2_000_000_000));
    }

    #[test]
    fn equal_is_shares_of_one() {
        let equal = split(
            1001,
            SplitMethod::Equal,
            &[1, 2, 3].map(|user_id| Part {
                user_id,
                value: None,
            }),
        )
        .unwrap();
        let ones = split(
            1001,
            SplitMethod::Shares,
            &[1, 2, 3].map(|user_id| Part {
                user_id,
                value: Some(1),
            }),
        )
        .unwrap();
        let amounts = |shares: &[Share]| shares.iter().map(|s| s.amount).collect::<Vec<_>>();
        assert_eq!(amounts(&equal), amounts(&ones));
        assert_eq!(amounts(&equal), [334, 334, 333]);
    }
}
