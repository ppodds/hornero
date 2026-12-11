//! `#[derive(ValidationDoc)]`, re-exported by hornero-validation with its `openapi` feature:
//! reads a struct's `#[garde(..)]` rules and implements hornero-openapi's `SchemaRules` with
//! them, so the OpenAPI document states the limits validation enforces.

use proc_macro::TokenStream;
use proc_macro2::{TokenStream as TokenStream2, TokenTree};
use quote::{ToTokens, quote};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Data, DeriveInput, Expr, Fields, GenericArgument, Ident, LitStr, PathArguments,
    Token, Type, parse_macro_input,
};

/// Documents a struct's `#[garde(..)]` rules in the OpenAPI document: lengths, ranges, patterns,
/// formats, `inner` and `dive`. Derive it next to `Validate` and `ToSchema` (or `IntoParams`);
/// see hornero-validation's `ValidationDoc`.
#[proc_macro_derive(ValidationDoc, attributes(garde))]
pub fn derive_validation_doc(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "`ValidationDoc` documents the fields of a struct; derive it on a struct with named fields",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "`ValidationDoc` documents the fields of a struct; derive it on a struct with named fields",
        ));
    };
    let rename_all = serde_rename_all(&input.attrs)?;
    let private = quote!(::hornero::openapi::__private);

    let mut entries = Vec::new();
    for field in &fields.named {
        if serde_skips(&field.attrs)? {
            continue;
        }
        let mut rules = Vec::new();
        let mut dive = false;
        for attr in field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("garde"))
        {
            let parsed =
                attr.parse_args_with(Punctuated::<GardeRule, Token![,]>::parse_terminated)?;
            for rule in parsed {
                match rule {
                    GardeRule::Dive => dive = true,
                    GardeRule::Rule(rule) => rules.push(*rule),
                    GardeRule::Other => {}
                }
            }
        }
        let nested = if dive {
            match leaf(&field.ty) {
                Some(leaf) => {
                    quote!((&&#private::Probe::<#leaf>::new()).schema_rules())
                }
                None => quote!(::core::option::Option::None),
            }
        } else {
            quote!(::core::option::Option::None)
        };
        if rules.is_empty() && !dive {
            continue;
        }
        let ident = field.ident.as_ref().expect("named fields have names");
        let name = match serde_rename(&field.attrs)? {
            Some(name) => name,
            None => rename(&ident.unraw().to_string(), rename_all.as_deref()),
        };
        let rules = lower(rules, Some(&field.ty));
        let rules = rules.iter().map(|rule| rule.tokens(&private));
        entries.push(quote! {
            #private::FieldRules::new(#name, ::std::vec![#(#rules),*], #nested)
        });
    }

    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics #private::SchemaRules for #ident #ty_generics #where_clause {
            fn fields() -> ::std::vec::Vec<#private::FieldRules> {
                #[allow(unused_imports)]
                use #private::{
                    IsNumber as _, NoSchemaRulesProbe as _, NotNumber as _, SchemaRulesProbe as _,
                };
                ::std::vec![#(#entries),*]
            }
        }
    })
}

/// One rule in `#[garde(..)]`.
enum GardeRule {
    Rule(Box<Rule>),
    Dive,
    /// A rule the document cannot state: `custom`, `ascii`, `skip`, ...
    Other,
}

impl GardeRule {
    fn rule(rule: Rule) -> Self {
        Self::Rule(Box::new(rule))
    }
}

/// A rule the document states.
enum Rule {
    Length {
        mode: &'static str,
        min: Option<Expr>,
        max: Option<Expr>,
    },
    Range {
        min: Option<Expr>,
        max: Option<Expr>,
    },
    Pattern(Pattern),
    Email,
    Url,
    Inner(Vec<Rule>),
}

enum Pattern {
    Literal(LitStr),
    /// A static regex: `pattern(USERNAME)`.
    Path(Expr),
}

impl Parse for GardeRule {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let name = Ident::parse_any(input)?;
        let content = if input.peek(syn::token::Paren) {
            let content;
            syn::parenthesized!(content in input);
            Some(content.parse::<TokenStream2>()?)
        } else {
            None
        };
        let args = || content.clone().unwrap_or_default();
        Ok(match name.to_string().as_str() {
            "dive" => GardeRule::Dive,
            "email" => GardeRule::rule(Rule::Email),
            "url" => GardeRule::rule(Rule::Url),
            "length" => {
                let args = syn::parse2::<Bounds>(args())?;
                GardeRule::rule(Rule::Length {
                    mode: args.mode.unwrap_or("Simple"),
                    min: args.min,
                    max: args.max,
                })
            }
            "range" => {
                let args = syn::parse2::<Bounds>(args())?;
                GardeRule::rule(Rule::Range {
                    min: args.min,
                    max: args.max,
                })
            }
            "pattern" => {
                let tokens = args();
                match syn::parse2::<LitStr>(tokens.clone()) {
                    Ok(literal) => GardeRule::rule(Rule::Pattern(Pattern::Literal(literal))),
                    Err(_) if mentions_self(&tokens) => GardeRule::Other,
                    Err(_) => GardeRule::rule(Rule::Pattern(Pattern::Path(syn::parse2(tokens)?))),
                }
            }
            "inner" => {
                let rules = Punctuated::<GardeRule, Token![,]>::parse_terminated
                    .parse2(args())?
                    .into_iter()
                    .filter_map(|rule| match rule {
                        GardeRule::Rule(rule) => Some(*rule),
                        GardeRule::Dive | GardeRule::Other => None,
                    })
                    .collect::<Vec<_>>();
                if rules.is_empty() {
                    GardeRule::Other
                } else {
                    GardeRule::rule(Rule::Inner(rules))
                }
            }
            _ => GardeRule::Other,
        })
    }
}

/// The arguments of `length(..)` and `range(..)`.
struct Bounds {
    mode: Option<&'static str>,
    min: Option<Expr>,
    max: Option<Expr>,
}

impl Parse for Bounds {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut bounds = Bounds {
            mode: None,
            min: None,
            max: None,
        };
        while !input.is_empty() {
            let name = Ident::parse_any(input)?;
            if input.peek(Token![=]) {
                input.parse::<Token![=]>()?;
                let value: Expr = input.parse()?;
                // A bound computed from the value being validated has no single value.
                let value = (!mentions_self(&value.to_token_stream())).then_some(value);
                match name.to_string().as_str() {
                    "min" => bounds.min = value,
                    "max" => bounds.max = value,
                    "equal" => {
                        bounds.min = value.clone();
                        bounds.max = value;
                    }
                    _ => {}
                }
            } else {
                bounds.mode = match name.to_string().as_str() {
                    "simple" => Some("Simple"),
                    "bytes" => Some("Bytes"),
                    "chars" => Some("Chars"),
                    "graphemes" => Some("Graphemes"),
                    "utf16" => Some("Utf16"),
                    _ => None,
                };
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(bounds)
    }
}

impl Rule {
    fn tokens(&self, private: &TokenStream2) -> TokenStream2 {
        let some = |value: &Option<Expr>| match value {
            Some(value) => quote!(::core::option::Option::Some(#value)),
            None => quote!(::core::option::Option::None),
        };
        let number = |value: &Option<Expr>| match value {
            Some(value) => quote!((&&#private::NumberProbe(&(#value))).number()),
            None => quote!(::core::option::Option::None),
        };
        match self {
            Rule::Length { mode, min, max } => {
                let mode = Ident::new(mode, proc_macro2::Span::call_site());
                let (min, max) = (some(min), some(max));
                quote!(#private::Rule::Length {
                    mode: #private::LengthMode::#mode,
                    min: #min,
                    max: #max,
                })
            }
            Rule::Range { min, max } => {
                let (min, max) = (number(min), number(max));
                quote!(#private::Rule::Range { min: #min, max: #max })
            }
            Rule::Pattern(Pattern::Literal(literal)) => {
                quote!(#private::Rule::Pattern(::std::string::String::from(#literal)))
            }
            Rule::Pattern(Pattern::Path(path)) => quote!(#private::Rule::Pattern(
                ::std::string::ToString::to_string(::garde::rules::AsStr::as_str(&#path))
            )),
            Rule::Email => quote!(#private::Rule::Email),
            Rule::Url => quote!(#private::Rule::Url),
            Rule::Inner(rules) => {
                let rules = rules.iter().map(|rule| rule.tokens(private));
                quote!(#private::Rule::Inner(::std::vec![#(#rules),*]))
            }
        }
    }
}

fn mentions_self(tokens: &TokenStream2) -> bool {
    tokens.clone().into_iter().any(|token| match token {
        TokenTree::Ident(ident) => ident == "self",
        TokenTree::Group(group) => mentions_self(&group.stream()),
        _ => false,
    })
}

/// The type a `dive` field dives into: `T` of `T`, `Option<T>`, `Vec<T>`, `Box<T>` and their
/// combinations. None for a generic type, which has no component of its own.
/// Resolves `inner(..)` against the type it is on. garde's `inner` on an `Option<T>` checks the
/// `T`, which is the same schema in the document (utoipa adds `null` to it): its rules join the
/// field's own. On a collection it checks the elements: the schema's `items`. `ty` is `None` where
/// it cannot be told; the document then decides by the schema.
fn lower(rules: Vec<Rule>, ty: Option<&Type>) -> Vec<Rule> {
    let mut lowered = Vec::new();
    for rule in rules {
        match rule {
            Rule::Inner(inner) => match ty.and_then(|ty| generic_argument(ty, &["Option"])) {
                Some(value) => lowered.extend(lower(inner, Some(value))),
                None => {
                    let element = ty.and_then(element);
                    lowered.push(Rule::Inner(lower(inner, element)));
                }
            },
            rule => lowered.push(rule),
        }
    }
    lowered
}

/// The elements of a collection garde's `inner` goes into: `Vec<T>`, `[T; N]`, `Box<[T]>`,
/// `&[T]`.
fn element(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Array(array) => Some(&array.elem),
        Type::Reference(reference) => match &*reference.elem {
            Type::Slice(slice) => Some(&slice.elem),
            _ => None,
        },
        Type::Path(_) => {
            generic_argument(ty, &["Vec"]).or_else(|| match generic_argument(ty, &["Box"])? {
                Type::Slice(slice) => Some(&*slice.elem),
                _ => None,
            })
        }
        _ => None,
    }
}

/// The type argument of `ty` when it is one of `names`, such as the `T` of `Option<T>`.
fn generic_argument<'a>(ty: &'a Type, names: &[&str]) -> Option<&'a Type> {
    let Type::Path(path) = ty else {
        return None;
    };
    let segment = path.path.segments.last()?;
    if !names.iter().any(|name| segment.ident == name) {
        return None;
    }
    match &segment.arguments {
        PathArguments::AngleBracketed(args) => match args.args.first()? {
            GenericArgument::Type(inner) => Some(inner),
            _ => None,
        },
        _ => None,
    }
}

fn leaf(ty: &Type) -> Option<&Type> {
    let Type::Path(path) = ty else {
        return None;
    };
    let segment = path.path.segments.last()?;
    match &segment.arguments {
        PathArguments::None => Some(ty),
        PathArguments::AngleBracketed(args)
            if matches!(
                segment.ident.to_string().as_str(),
                "Option" | "Vec" | "VecDeque" | "Box" | "Arc" | "Rc"
            ) =>
        {
            match args.args.first()? {
                GenericArgument::Type(inner) => leaf(inner),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `#[serde(rename_all = "..")]` on the struct, as it deserializes.
fn serde_rename_all(attrs: &[Attribute]) -> syn::Result<Option<String>> {
    let mut found = None;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename_all") {
                found = renamed(&meta)?.or(found.take());
            } else {
                skip_meta(&meta)?;
            }
            Ok(())
        })?;
    }
    Ok(found)
}

/// `#[serde(rename = "..")]` on a field, as it deserializes.
fn serde_rename(attrs: &[Attribute]) -> syn::Result<Option<String>> {
    let mut found = None;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename") {
                found = renamed(&meta)?.or(found.take());
            } else {
                skip_meta(&meta)?;
            }
            Ok(())
        })?;
    }
    Ok(found)
}

/// Whether serde leaves the field out of the input: `skip`, `skip_deserializing` or `flatten`,
/// whose fields are the flattened type's.
fn serde_skips(attrs: &[Attribute]) -> syn::Result<bool> {
    let mut skips = false;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("skip")
                || meta.path.is_ident("skip_deserializing")
                || meta.path.is_ident("flatten")
            {
                skips = true;
            } else {
                skip_meta(&meta)?;
            }
            Ok(())
        })?;
    }
    Ok(skips)
}

/// The deserializing name of `rename = ".."` or `rename(deserialize = "..")`.
fn renamed(meta: &syn::meta::ParseNestedMeta) -> syn::Result<Option<String>> {
    if meta.input.peek(Token![=]) {
        return Ok(Some(meta.value()?.parse::<LitStr>()?.value()));
    }
    let mut found = None;
    meta.parse_nested_meta(|nested| {
        let value = nested.value()?.parse::<LitStr>()?.value();
        if nested.path.is_ident("deserialize") {
            found = Some(value);
        }
        Ok(())
    })?;
    Ok(found)
}

fn skip_meta(meta: &syn::meta::ParseNestedMeta) -> syn::Result<()> {
    if meta.input.peek(Token![=]) {
        meta.value()?.parse::<Expr>()?;
    } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|nested| skip_meta(&nested))?;
    }
    Ok(())
}

/// A snake_case field name under serde's `rename_all`.
fn rename(field: &str, rule: Option<&str>) -> String {
    let words: Vec<&str> = field.split('_').filter(|word| !word.is_empty()).collect();
    let capitalize = |word: &str| {
        let mut chars = word.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect::<String>())
            .unwrap_or_default()
    };
    match rule {
        Some("lowercase") => field.to_lowercase(),
        Some("UPPERCASE") => field.to_uppercase(),
        Some("PascalCase") => words.iter().map(|word| capitalize(word)).collect(),
        Some("camelCase") => words
            .iter()
            .enumerate()
            .map(|(i, word)| {
                if i == 0 {
                    (*word).to_owned()
                } else {
                    capitalize(word)
                }
            })
            .collect(),
        Some("SCREAMING_SNAKE_CASE") => field.to_uppercase(),
        Some("kebab-case") => field.replace('_', "-"),
        Some("SCREAMING-KEBAB-CASE") => field.replace('_', "-").to_uppercase(),
        _ => field.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::rename;

    #[test]
    fn fields_are_renamed_as_serde_does() {
        assert_eq!(rename("payer_id", None), "payer_id");
        assert_eq!(rename("payer_id", Some("camelCase")), "payerId");
        assert_eq!(rename("payer_id", Some("PascalCase")), "PayerId");
        assert_eq!(rename("payer_id", Some("kebab-case")), "payer-id");
        assert_eq!(rename("payer_id", Some("SCREAMING_SNAKE_CASE")), "PAYER_ID");
        assert_eq!(rename("payer_id", Some("SCREAMING-KEBAB-CASE")), "PAYER-ID");
    }
}
