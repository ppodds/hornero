//! `#[derive(ErrorStatus)]`: the status of each variant of a domain error, written on the type.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{Attribute, Data, DeriveInput, Fields, Ident, LitInt, LitStr, Token};

/// `#[status(404, description = "..")]` or `#[status(422, details)]`.
struct Status {
    code: u16,
    description: Option<LitStr>,
    details: bool,
}

impl Parse for Status {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let code: LitInt = input.parse()?;
        let value: u16 = code.base10_parse()?;
        if !(400..=599).contains(&value) {
            return Err(syn::Error::new(
                code.span(),
                "expected an error status code between 400 and 599",
            ));
        }
        let mut status = Status {
            code: value,
            description: None,
            details: false,
        };
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let key: Ident = input.parse()?;
            match key.to_string().as_str() {
                "details" if value >= 500 => {
                    return Err(syn::Error::new_spanned(
                        key,
                        "a 5xx answers with `internal server error` and sends nothing of the error, so it takes no `details`",
                    ));
                }
                "details" => status.details = true,
                "description" => {
                    input.parse::<Token![=]>()?;
                    status.description = Some(input.parse()?);
                }
                _ => {
                    return Err(syn::Error::new_spanned(
                        key,
                        "unknown option; expected `description = \"..\"` or `details`",
                    ));
                }
            }
        }
        Ok(status)
    }
}

/// The one `#[status(..)]` among `attrs`, or an error at `span`.
fn status(attrs: &[Attribute], span: Span, what: &str) -> syn::Result<Status> {
    let mut found = attrs.iter().filter(|attr| attr.path().is_ident("status"));
    let Some(attr) = found.next() else {
        return Err(syn::Error::new(
            span,
            format!("{what} needs `#[status(code)]`, such as `#[status(404)]`"),
        ));
    };
    if let Some(extra) = found.next() {
        return Err(syn::Error::new_spanned(
            extra,
            "one `#[status(..)]` per variant",
        ));
    }
    attr.parse_args()
}

/// One variant (or the struct): its name, pattern and status.
struct Answer {
    name: String,
    pattern: TokenStream,
    status: Status,
    /// The one field `details` sends, as the answer's `errors`.
    details: Option<TokenStream>,
}

fn answer(name: &Ident, path: TokenStream, fields: &Fields, status: Status) -> syn::Result<Answer> {
    // A 422's `errors` are documented as `FieldError`s (the `ValidationProblem` schema), so its
    // field must be them: the binding is typed, and anything else is a compile error at the field.
    let details = |field: &syn::Field| {
        if status.code == 422 {
            quote_spanned! {field.ty.span()=> {
                let __errors: &::std::vec::Vec<::hornero::FieldError> = __details;
                __errors
            }}
        } else {
            quote!(__details)
        }
    };
    let (pattern, details) = if status.details {
        match fields {
            Fields::Named(named) if named.named.len() == 1 => {
                let field = named.named[0].ident.as_ref().expect("named field");
                (
                    quote!(#path { #field: __details }),
                    Some(details(&named.named[0])),
                )
            }
            Fields::Unnamed(unnamed) if unnamed.unnamed.len() == 1 => {
                (quote!(#path(__details)), Some(details(&unnamed.unnamed[0])))
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    name,
                    "`details` sends the variant's one field as the problem's `errors`, so the variant needs exactly one field",
                ));
            }
        }
    } else {
        (quote!(#path { .. }), None)
    };
    Ok(Answer {
        name: name.to_string(),
        pattern,
        status,
        details,
    })
}

pub(crate) fn derive(input: TokenStream) -> syn::Result<TokenStream> {
    let input: DeriveInput = syn::parse2(input)?;
    let ident = &input.ident;
    let answers = match &input.data {
        Data::Enum(data) => {
            if data.variants.is_empty() {
                return Err(syn::Error::new_spanned(
                    ident,
                    "an `ErrorStatus` enum needs variants",
                ));
            }
            if let Some(attr) = input
                .attrs
                .iter()
                .find(|attr| attr.path().is_ident("status"))
            {
                return Err(syn::Error::new_spanned(
                    attr,
                    "an enum's statuses are written on its variants: move `#[status(..)]` to each of them",
                ));
            }
            data.variants
                .iter()
                .map(|variant| {
                    let name = &variant.ident;
                    let status = status(
                        &variant.attrs,
                        name.span(),
                        &format!("the variant `{name}`"),
                    )?;
                    answer(name, quote!(Self::#name), &variant.fields, status)
                })
                .collect::<syn::Result<Vec<_>>>()?
        }
        Data::Struct(data) => {
            let status = status(&input.attrs, ident.span(), &format!("`{ident}`"))?;
            vec![answer(ident, quote!(Self), &data.fields, status)?]
        }
        Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                ident,
                "`ErrorStatus` is derived for enums and structs",
            ));
        }
    };

    let arms = answers.iter().map(|answer| {
        let pattern = &answer.pattern;
        let code = answer.status.code;
        let status = quote!(::hornero::axum::http::StatusCode::from_u16(#code).expect("a valid status code"));
        let mut error = if code >= 500 {
            quote!(::hornero::HttpError::new(#status, "internal server error"))
        } else {
            quote!(::hornero::HttpError::new(#status, ::std::string::ToString::to_string(self)))
        };
        if let Some(details) = &answer.details {
            error = quote!(#error.with_details(#details));
        }
        quote!(#pattern => #error,)
    });
    let statuses = answers.iter().map(|answer| {
        let name = &answer.name;
        let code = answer.status.code;
        let description = match &answer.status.description {
            Some(description) => quote!(::core::option::Option::Some(#description)),
            None => quote!(::core::option::Option::None),
        };
        let details = answer.status.details;
        quote! {
            ::hornero::VariantStatus {
                variant: #name,
                status: #code,
                description: #description,
                details: #details,
            }
        }
    });

    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics ::hornero::ErrorStatus for #ident #ty_generics #where_clause {
            fn answer(&self) -> ::hornero::HttpError {
                #[allow(unused_variables)]
                match self {
                    #(#arms)*
                }
            }

            fn statuses() -> &'static [::hornero::VariantStatus] {
                &[#(#statuses),*]
            }
        }
    })
}
