//! Validation rules shared by several modules.

use chrono::NaiveDate;

/// The most members a group may have: the bound of a split's participants, and of the
/// settlement search.
pub const MAX_MEMBERS: usize = 50;

/// Rejects text that is only whitespace: names are stored trimmed.
pub fn not_blank(value: &str, _: &()) -> garde::Result {
    if value.trim().is_empty() {
        return Err(garde::Error::new("must not be blank"));
    }
    Ok(())
}

/// [`not_blank`] for an optional field: absent is fine.
pub fn not_blank_if_present(value: &Option<String>, ctx: &()) -> garde::Result {
    value
        .as_deref()
        .map_or(Ok(()), |value| not_blank(value, ctx))
}

/// The end of a date range must not come before its start:
/// `#[garde(custom(not_before(&self.from)))]` on the `to` field.
pub fn not_before(
    from: &Option<NaiveDate>,
) -> impl FnOnce(&Option<NaiveDate>, &()) -> garde::Result + '_ {
    move |to, _| match (from, to) {
        (Some(from), Some(to)) if to < from => Err(garde::Error::new("must not be before `from`")),
        _ => Ok(()),
    }
}

/// The fields a DTO fails validation on, each once and sorted, for the tests of every module.
#[cfg(test)]
pub(crate) fn invalid_fields<T: garde::Validate<Context = ()>>(value: &T) -> Vec<String> {
    let Err(report) = value.validate() else {
        return Vec::new();
    };
    let fields: std::collections::BTreeSet<String> =
        report.iter().map(|(path, _)| path.to_string()).collect();
    fields.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Option<NaiveDate> {
        Some(text.parse().unwrap())
    }

    #[test]
    fn blank_text_is_rejected() {
        assert!(not_blank("Food", &()).is_ok());
        assert!(not_blank(" 午餐 ", &()).is_ok());
        // U+3000 is the full-width space of CJK input methods.
        for blank in ["", " ", "\t\n", "\u{3000}"] {
            assert!(not_blank(blank, &()).is_err(), "{blank:?} is blank");
        }
    }

    #[test]
    fn an_absent_optional_text_is_not_blank() {
        assert!(not_blank_if_present(&None, &()).is_ok());
        assert!(not_blank_if_present(&Some("Food".into()), &()).is_ok());
        assert!(not_blank_if_present(&Some("  ".into()), &()).is_err());
    }

    #[test]
    fn a_range_may_not_end_before_it_starts() {
        let check = |from: Option<NaiveDate>, to: Option<NaiveDate>| not_before(&from)(&to, &());
        assert!(check(day("2026-12-01"), day("2026-12-31")).is_ok());
        assert!(
            check(day("2026-12-01"), day("2026-12-01")).is_ok(),
            "both ends are inclusive"
        );
        assert!(check(day("2026-12-02"), day("2026-12-01")).is_err());
        // Either end may be open.
        assert!(check(None, day("2026-12-01")).is_ok());
        assert!(check(day("2026-12-01"), None).is_ok());
        assert!(check(None, None).is_ok());
    }
}
