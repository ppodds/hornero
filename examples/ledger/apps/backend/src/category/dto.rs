use garde::Validate;
use hornero::openapi::{IntoParams, ToSchema};
use serde::Deserialize;

use crate::common::{not_blank, not_blank_if_present};
use crate::entity::Kind;

/// A new category.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCategory {
    /// 1 to 30 characters, trimmed; unique among the categories of the same kind.
    #[garde(length(chars, min = 1, max = 30), custom(not_blank))]
    #[schema(min_length = 1, max_length = 30, example = "Food")]
    pub name: String,
    #[garde(skip)]
    pub kind: Kind,
    /// A `#RRGGBB` color.
    #[garde(pattern(r"^#[0-9a-fA-F]{6}$"))]
    #[schema(pattern = r"^#[0-9a-fA-F]{6}$", example = "#f97316")]
    pub color: String,
    /// 1 to 8 characters, usually one emoji.
    #[garde(length(chars, min = 1, max = 8))]
    #[schema(min_length = 1, max_length = 8, example = "🍜")]
    pub icon: String,
}

/// Changes to a category; absent fields stay as they are. The kind cannot change: the category's
/// transactions would change sides with it.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateCategory {
    /// 1 to 30 characters, trimmed.
    #[garde(inner(length(chars, min = 1, max = 30)), custom(not_blank_if_present))]
    #[schema(nullable = false, min_length = 1, max_length = 30)]
    pub name: Option<String>,
    /// A `#RRGGBB` color.
    #[garde(inner(pattern(r"^#[0-9a-fA-F]{6}$")))]
    #[schema(nullable = false, pattern = r"^#[0-9a-fA-F]{6}$")]
    pub color: Option<String>,
    /// 1 to 8 characters.
    #[garde(inner(length(chars, min = 1, max = 8)))]
    #[schema(nullable = false, min_length = 1, max_length = 8)]
    pub icon: Option<String>,
}

/// Filters for the category list.
#[derive(Deserialize, Validate, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CategoryQuery {
    /// Only the categories of this kind.
    #[garde(skip)]
    pub kind: Option<Kind>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::common::invalid_fields;

    fn create(changes: Value) -> CreateCategory {
        let mut body =
            json!({ "name": "餐飲", "kind": "expense", "color": "#F97316", "icon": "🍜" });
        body.as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn a_complete_category_is_valid() {
        assert!(invalid_fields(&create(json!({}))).is_empty());
    }

    #[test]
    fn names_are_counted_in_characters() {
        // 30 CJK characters are 90 bytes: the limit counts characters, as the front end does.
        assert!(invalid_fields(&create(json!({ "name": "飯".repeat(30) }))).is_empty());
        for name in ["飯".repeat(31), String::new(), "   ".into()] {
            assert_eq!(
                invalid_fields(&create(json!({ "name": name }))),
                ["name"],
                "{name:?}"
            );
        }
    }

    #[test]
    fn colors_are_six_digit_hex() {
        assert!(invalid_fields(&create(json!({ "color": "#a1b2c3" }))).is_empty());
        for color in ["#abc", "f97316", "#f9731g", "#f973160", "red"] {
            assert_eq!(
                invalid_fields(&create(json!({ "color": color }))),
                ["color"],
                "{color:?}"
            );
        }
    }

    #[test]
    fn icons_are_one_to_eight_characters() {
        // A family emoji is 7 characters joined by zero-width joiners, but one symbol on screen.
        assert!(invalid_fields(&create(json!({ "icon": "👨‍👩‍👧‍👦" }))).is_empty());
        assert!(invalid_fields(&create(json!({ "icon": "12345678" }))).is_empty());
        for icon in ["", "123456789"] {
            assert_eq!(
                invalid_fields(&create(json!({ "icon": icon }))),
                ["icon"],
                "{icon:?}"
            );
        }
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let body =
            json!({ "name": "餐飲", "kind": "expense", "color": "#f97316", "icon": "🍜", "id": 7 });
        assert!(serde_json::from_value::<CreateCategory>(body).is_err());
    }

    #[test]
    fn an_update_checks_only_the_fields_it_sends() {
        let update = |body: Value| serde_json::from_value::<UpdateCategory>(body).unwrap();
        assert!(invalid_fields(&update(json!({}))).is_empty());
        assert!(invalid_fields(&update(json!({ "color": "#000000" }))).is_empty());
        assert_eq!(invalid_fields(&update(json!({ "name": " " }))), ["name"]);
        assert_eq!(invalid_fields(&update(json!({ "icon": "" }))), ["icon"]);
        // The kind is fixed at creation.
        assert!(serde_json::from_value::<UpdateCategory>(json!({ "kind": "income" })).is_err());
    }
}
