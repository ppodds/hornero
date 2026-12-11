//! Validation rules in the document: `#[derive(ValidationDoc)]` (from hornero-validation) lists
//! what garde checks of each field, and the document adds it to the schemas utoipa made. The
//! types are what the derive generates, reached through `__private`: hidden, not an API. The
//! values are computed at run time, so a rule written with a constant (`max = MAX_MEMBERS`)
//! documents its value, which utoipa's attributes, taking only literals, cannot.

use utoipa::Number;
use utoipa::openapi::RefOr;
use utoipa::openapi::path::Parameter;
use utoipa::openapi::schema::{ArrayItems, KnownFormat, Schema, SchemaFormat, SchemaType, Type};

#[doc(hidden)]
/// What a type's validation checks, field by field: implemented by `#[derive(ValidationDoc)]`.
pub trait SchemaRules {
    /// The rules of each field that has some.
    fn fields() -> Vec<FieldRules>;
}

#[doc(hidden)]
/// The rules of one field, under the name it has in JSON.
pub struct FieldRules {
    pub(crate) name: &'static str,
    pub(crate) rules: Vec<Rule>,
    pub(crate) nested: Option<Nested>,
}

impl FieldRules {
    /// The field `name`, with `rules`; `nested` for `#[garde(dive)]`.
    pub fn new(name: &'static str, rules: Vec<Rule>, nested: Option<Nested>) -> Self {
        Self {
            name,
            rules,
            nested,
        }
    }
}

#[doc(hidden)]
/// One garde rule the document can state.
pub enum Rule {
    /// `length(mode, min, max)`.
    Length {
        /// What it counts.
        mode: LengthMode,
        /// The least, if any.
        min: Option<usize>,
        /// The most, if any.
        max: Option<usize>,
    },
    /// `range(min, max)`, for numbers: `None` for a bound that is not one.
    Range {
        /// The least, if any.
        min: Option<Number>,
        /// The most, if any.
        max: Option<Number>,
    },
    /// `pattern(..)`.
    Pattern(String),
    /// `email`.
    Email,
    /// `url`.
    Url,
    /// `inner(..)`: the rules of an array's items, or of an `Option`'s value.
    Inner(Vec<Rule>),
}

#[doc(hidden)]
/// What garde's `length` counts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LengthMode {
    /// The default: bytes for strings, elements for collections.
    Simple,
    /// `bytes`.
    Bytes,
    /// `chars`: what JSON Schema counts.
    Chars,
    /// `graphemes`.
    Graphemes,
    /// `utf16`: UTF-16 code units.
    Utf16,
}

#[doc(hidden)]
/// A type whose rules apply where a field dives into it, or a body's type: its component name,
/// and its rules.
#[derive(Clone, Copy)]
pub struct Nested {
    pub(crate) name: fn() -> String,
    pub(crate) type_name: &'static str,
    pub(crate) fields: fn() -> Vec<FieldRules>,
}

impl Nested {
    pub(crate) fn new(
        name: fn() -> String,
        type_name: &'static str,
        fields: fn() -> Vec<FieldRules>,
    ) -> Self {
        Self {
            name,
            type_name,
            fields,
        }
    }
}

#[doc(hidden)]
/// The rules of a type extracted as parameters.
#[derive(Clone, Copy)]
pub struct ParamRules {
    pub(crate) type_name: &'static str,
    pub(crate) fields: fn() -> Vec<FieldRules>,
}

impl ParamRules {
    pub(crate) fn new(type_name: &'static str, fields: fn() -> Vec<FieldRules>) -> Self {
        Self { type_name, fields }
    }
}

#[doc(hidden)]
/// A number for a `range` bound: integers and floats are; anything else (a date, say) is not
/// documented.
pub trait RuleNumber {
    /// The bound as a JSON number.
    fn number(&self) -> Option<Number>;
}

macro_rules! rule_numbers {
    ($($ty:ty => $variant:ident as $as:ty),* $(,)?) => {
        $(impl RuleNumber for $ty {
            fn number(&self) -> Option<Number> {
                <$as>::try_from(*self).ok().map(Number::$variant)
            }
        })*
    };
}

rule_numbers!(
    i8 => Int as isize,
    i16 => Int as isize,
    i32 => Int as isize,
    i64 => Int as isize,
    i128 => Int as isize,
    isize => Int as isize,
    u8 => UInt as usize,
    u16 => UInt as usize,
    u32 => UInt as usize,
    u64 => UInt as usize,
    u128 => UInt as usize,
    usize => UInt as usize,
);

impl RuleNumber for f32 {
    fn number(&self) -> Option<Number> {
        Some(Number::Float(f64::from(*self)))
    }
}

impl RuleNumber for f64 {
    fn number(&self) -> Option<Number> {
        Some(Number::Float(*self))
    }
}

/// Adds `nested`'s rules to its component schema in `schemas`, and to the types its fields dive
/// into. `applied` holds the components done already, so each is done once.
pub(crate) fn apply_to_component(
    schemas: &mut std::collections::BTreeMap<String, RefOr<Schema>>,
    nested: Nested,
    applied: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let name = (nested.name)();
    if applied.contains(&name) {
        return;
    }
    applied.push(name.clone());
    let type_name = short(nested.type_name);
    let mut dives = Vec::new();
    {
        let Some(RefOr::T(Schema::Object(object))) = schemas.get_mut(&name) else {
            warnings.push(format!(
                "`{type_name}` has validation rules, but its schema `{name}` is not an object with properties (an `allOf`, an enum, ...), so they are not documented"
            ));
            return;
        };
        for field in (nested.fields)() {
            let label = format!("{type_name}.{}", field.name);
            let Some(property) = object.properties.get_mut(field.name) else {
                warnings.push(format!(
                    "`{label}` has validation rules, but the schema of `{type_name}` has no property `{}`; rename it the same way in `#[garde]`'s struct and its schema",
                    field.name
                ));
                continue;
            };
            for rule in &field.rules {
                apply(property, rule, &label, warnings);
            }
            dives.extend(field.nested);
        }
    }
    for nested in dives {
        apply_to_component(schemas, nested, applied, warnings);
    }
}

/// Adds the rules of `rules` to the parameters named like its fields.
pub(crate) fn apply_to_params(
    params: &mut [Parameter],
    rules: ParamRules,
    warnings: &mut Vec<String>,
) {
    let type_name = short(rules.type_name);
    for field in (rules.fields)() {
        let label = format!("{type_name}.{}", field.name);
        let Some(param) = params.iter_mut().find(|param| param.name == field.name) else {
            warnings.push(format!(
                "`{label}` has validation rules, but `{type_name}` has no parameter `{}`; rename it the same way in `#[garde]`'s struct and its parameters",
                field.name
            ));
            continue;
        };
        let Some(schema) = param.schema.as_mut() else {
            continue;
        };
        for rule in &field.rules {
            apply(schema, rule, &label, warnings);
        }
    }
}

fn apply(schema: &mut RefOr<Schema>, rule: &Rule, label: &str, warnings: &mut Vec<String>) {
    match schema {
        RefOr::T(schema) => apply_to_schema(schema, rule, label, warnings),
        RefOr::Ref(_) => warnings.push(format!(
            "`{label}`: its rule `{}` is not documented, because its schema is a `$ref`",
            rule.keyword()
        )),
    }
}

fn apply_to_schema(schema: &mut Schema, rule: &Rule, label: &str, warnings: &mut Vec<String>) {
    // `Option<T>` is `T` or null in JSON Schema: `inner` rules are the value's.
    if let (Rule::Inner(rules), Schema::Object(_)) = (rule, &*schema) {
        for rule in rules {
            apply_to_schema(schema, rule, label, warnings);
        }
        return;
    }
    match schema {
        // `Option<T>` of a named type: the rules are `T`'s.
        Schema::OneOf(one_of) => {
            for item in &mut one_of.items {
                if !is_null(item) {
                    apply(item, rule, label, warnings);
                }
            }
        }
        Schema::Array(array) => match rule {
            Rule::Length { min, max, .. } => {
                set(&mut array.min_items, *min, "minItems", label, warnings);
                set(&mut array.max_items, *max, "maxItems", label, warnings);
            }
            Rule::Inner(rules) => {
                if let ArrayItems::RefOrSchema(items) = &mut array.items {
                    for rule in rules {
                        apply(items, rule, label, warnings);
                    }
                }
            }
            _ => mismatch(rule, "an array", label, warnings),
        },
        Schema::Object(object) => match rule {
            Rule::Length { mode, min, max } => {
                if !has_type(&object.schema_type, Type::String) {
                    return mismatch(rule, "not a string", label, warnings);
                }
                if *mode != LengthMode::Chars {
                    return warnings.push(format!(
                        "`{label}`: its `length` counts {}, but JSON Schema counts characters, so it is not documented; use `length(chars, ..)`",
                        mode.counts()
                    ));
                }
                set(&mut object.min_length, *min, "minLength", label, warnings);
                set(&mut object.max_length, *max, "maxLength", label, warnings);
            }
            Rule::Range { min, max } => {
                // utoipa gives unsigned integers `minimum: 0`; a rule raising it is no conflict.
                let unsigned = object.minimum.as_ref().is_some_and(|n| as_f64(n) == 0.0);
                if unsigned && min.as_ref().is_some_and(|n| as_f64(n) >= 0.0) {
                    object.minimum = None;
                }
                set(&mut object.minimum, min.clone(), "minimum", label, warnings);
                set(&mut object.maximum, max.clone(), "maximum", label, warnings);
            }
            Rule::Pattern(pattern) => {
                let pattern = Some(pattern.clone());
                set(&mut object.pattern, pattern, "pattern", label, warnings);
            }
            Rule::Email => {
                let email = Some(SchemaFormat::KnownFormat(KnownFormat::Email));
                set(&mut object.format, email, "format", label, warnings);
            }
            Rule::Url => {
                let uri = Some(SchemaFormat::Custom("uri".into()));
                set(&mut object.format, uri, "format", label, warnings);
            }
            Rule::Inner(_) => unreachable!("handled above"),
        },
        _ => mismatch(rule, "a composite schema", label, warnings),
    }
}

/// Sets a keyword to the rule's value. A value the schema gives already is kept when it is the
/// same, and replaced with a warning when it differs: the rule is what runs.
fn set<T: Keyword>(
    slot: &mut Option<T>,
    value: Option<T>,
    keyword: &str,
    label: &str,
    warnings: &mut Vec<String>,
) {
    let Some(value) = value else {
        return;
    };
    if let Some(existing) = slot.as_ref()
        && !existing.same(&value)
    {
        warnings.push(format!(
            "`{label}`: the schema says {keyword} {}, but the validation rule says {}; the document follows the rule, so remove the one in `#[schema]` or `#[param]`",
            existing.show(),
            value.show()
        ));
    }
    *slot = Some(value);
}

/// A keyword's value.
trait Keyword {
    fn same(&self, other: &Self) -> bool;
    /// As JSON: `200`, `"^#[0-9a-f]{6}$"`.
    fn show(&self) -> String;
}

impl Keyword for usize {
    fn same(&self, other: &Self) -> bool {
        self == other
    }

    fn show(&self) -> String {
        self.to_string()
    }
}

impl Keyword for String {
    fn same(&self, other: &Self) -> bool {
        self == other
    }

    fn show(&self) -> String {
        format!("{self:?}")
    }
}

/// `1` from `#[schema(minimum = 1)]` and `1_i64` from a rule are the same number.
impl Keyword for Number {
    fn same(&self, other: &Self) -> bool {
        as_f64(self) == as_f64(other)
    }

    fn show(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl Keyword for SchemaFormat {
    fn same(&self, other: &Self) -> bool {
        self == other
    }

    fn show(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

fn as_f64(number: &Number) -> f64 {
    match number {
        Number::Int(n) => *n as f64,
        Number::UInt(n) => *n as f64,
        Number::Float(n) => *n,
    }
}

fn mismatch(rule: &Rule, what: &str, label: &str, warnings: &mut Vec<String>) {
    warnings.push(format!(
        "`{label}`: its rule `{}` is not documented, because its schema is {what}",
        rule.keyword()
    ));
}

fn has_type(schema_type: &SchemaType, wanted: Type) -> bool {
    match schema_type {
        SchemaType::Type(ty) => *ty == wanted,
        SchemaType::Array(types) => types.contains(&wanted),
        SchemaType::AnyValue => false,
    }
}

fn is_null(schema: &RefOr<Schema>) -> bool {
    matches!(
        schema,
        RefOr::T(Schema::Object(object)) if object.schema_type == SchemaType::Type(Type::Null)
    )
}

impl Rule {
    fn keyword(&self) -> &'static str {
        match self {
            Rule::Length { .. } => "length",
            Rule::Range { .. } => "range",
            Rule::Pattern(_) => "pattern",
            Rule::Email => "email",
            Rule::Url => "url",
            Rule::Inner(_) => "inner",
        }
    }
}

impl LengthMode {
    fn counts(self) -> &'static str {
        match self {
            LengthMode::Simple | LengthMode::Bytes => "bytes",
            LengthMode::Chars => "characters",
            LengthMode::Graphemes => "graphemes",
            LengthMode::Utf16 => "UTF-16 code units",
        }
    }
}

fn short(type_name: &str) -> String {
    crate::__private::short_type_name(type_name)
}
