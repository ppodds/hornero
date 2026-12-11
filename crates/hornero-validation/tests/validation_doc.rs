//! `#[derive(ValidationDoc)]`: the garde rules in the OpenAPI document.

use hornero::openapi::{IntoParams, OpenApiConfig, ToSchema, document, warnings};
use hornero::prelude::*;
use hornero_validation::garde::Validate;
use hornero_validation::{Valid, ValidationDoc};
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_PARTS: usize = 8;
const MAX_AMOUNT: i64 = 100_000_000_000;

#[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
#[allow(dead_code)]
struct CreateExpense {
    #[garde(length(chars, min = 1, max = 50))]
    title: String,
    #[garde(range(min = 1, max = MAX_AMOUNT))]
    amount: i64,
    #[garde(pattern(r"^#[0-9a-f]{6}$"))]
    color: String,
    #[garde(email)]
    contact: String,
    #[garde(inner(length(chars, max = 200)))]
    note: Option<String>,
    #[garde(length(min = 1, max = MAX_PARTS), dive)]
    parts: Vec<Part>,
    #[garde(inner(length(chars, min = 1)))]
    tags: Vec<String>,
    /// `inner` on an `Option` checks the `Vec`, and the `inner` in it the strings.
    #[garde(inner(length(max = 5), inner(length(chars, max = 20))))]
    labels: Option<Vec<String>>,
    #[garde(custom(|_: &String, _: &()| Ok(())))]
    unchecked: String,
}

#[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
#[allow(dead_code)]
struct Part {
    /// utoipa documents `minimum: 0` for unsigned integers; a rule raising it is no conflict.
    #[garde(range(min = 1))]
    weight: u32,
}

/// A rule `#[schema]` states differently, and one that counts bytes.
#[derive(Deserialize, Validate, ToSchema, ValidationDoc)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct Rename {
    #[garde(length(chars, max = 30))]
    #[schema(max_length = 40)]
    new_name: String,
    #[garde(length(max = 30))]
    old_name: String,
}

#[derive(Deserialize, Validate, IntoParams, ValidationDoc)]
#[allow(dead_code)]
struct Search {
    #[garde(range(min = 1, max = 100))]
    #[param(minimum = 1, maximum = 100)]
    limit: u32,
    #[garde(inner(length(chars, max = 100)))]
    q: Option<String>,
}

#[controller("/expenses")]
struct ExpenseController;

#[routes]
impl ExpenseController {
    #[post("/")]
    async fn create(&self, Valid(Json(input)): Valid<Json<CreateExpense>>) -> StatusCode {
        let _ = input;
        StatusCode::NO_CONTENT
    }

    #[get("/")]
    async fn search(&self, Valid(Query(query)): Valid<Query<Search>>) -> StatusCode {
        let _ = query;
        StatusCode::NO_CONTENT
    }

    #[put("/name")]
    async fn rename(&self, Valid(Json(input)): Valid<Json<Rename>>) -> StatusCode {
        let _ = input;
        StatusCode::NO_CONTENT
    }
}

#[module(controllers = [ExpenseController])]
struct ExpenseModule;

fn config() -> OpenApiConfig {
    OpenApiConfig::new("Expenses", "1.0")
}

fn doc() -> Value {
    let routes = Hornero::new(ExpenseModule).routes().unwrap();
    serde_json::to_value(document(&routes, &config())).unwrap()
}

fn property<'a>(doc: &'a Value, schema: &str, name: &str) -> &'a Value {
    &doc["components"]["schemas"][schema]["properties"][name]
}

#[test]
fn a_body_documents_its_rules() {
    let doc = doc();
    let title = property(&doc, "CreateExpense", "title");
    assert_eq!(
        (&title["minLength"], &title["maxLength"]),
        (&json!(1), &json!(50))
    );
    let amount = property(&doc, "CreateExpense", "amount");
    assert_eq!(amount["minimum"], 1);
    assert_eq!(amount["maximum"], 100_000_000_000_i64, "from a constant");
    assert_eq!(
        property(&doc, "CreateExpense", "color")["pattern"],
        "^#[0-9a-f]{6}$"
    );
    assert_eq!(
        property(&doc, "CreateExpense", "contact")["format"],
        "email"
    );
    assert_eq!(property(&doc, "CreateExpense", "note")["maxLength"], 200);
    let parts = property(&doc, "CreateExpense", "parts");
    assert_eq!(
        (&parts["minItems"], &parts["maxItems"]),
        (&json!(1), &json!(8))
    );
    assert_eq!(
        property(&doc, "CreateExpense", "tags")["items"]["minLength"],
        1
    );
    let labels = property(&doc, "CreateExpense", "labels");
    assert_eq!(labels["maxItems"], 5, "{labels}");
    assert_eq!(labels["items"]["maxLength"], 20, "{labels}");
    let unchecked = property(&doc, "CreateExpense", "unchecked");
    assert_eq!(
        unchecked,
        &json!({ "type": "string" }),
        "custom rules are not documented"
    );
}

#[test]
fn a_field_that_dives_documents_the_rules_of_its_type() {
    let doc = doc();
    assert_eq!(property(&doc, "Part", "weight")["minimum"], 1);
}

#[test]
fn query_parameters_document_their_rules() {
    let doc = doc();
    let params = doc["paths"]["/expenses"]["get"]["parameters"]
        .as_array()
        .unwrap();
    let param = |name: &str| params.iter().find(|p| p["name"] == name).unwrap();
    assert_eq!(param("limit")["schema"]["maximum"], 100);
    assert_eq!(param("q")["schema"]["maxLength"], 100);
}

#[test]
fn renamed_fields_are_found_and_conflicts_are_warnings() {
    let doc = doc();
    assert_eq!(
        property(&doc, "Rename", "newName")["maxLength"],
        30,
        "the rule is what runs"
    );
    assert!(
        property(&doc, "Rename", "oldName")
            .get("maxLength")
            .is_none()
    );
    let routes = Hornero::new(ExpenseModule).routes().unwrap();
    assert_eq!(
        warnings(&routes, &config()),
        [
            "`Rename.newName`: the schema says maxLength 40, but the validation rule says 30; the document follows the rule, so remove the one in `#[schema]` or `#[param]`",
            "`Rename.oldName`: its `length` counts bytes, but JSON Schema counts characters, so it is not documented; use `length(chars, ..)`",
        ],
        "a rule the schema states with the same value is no warning"
    );
}
