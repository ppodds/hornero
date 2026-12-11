use std::collections::BTreeMap;

use axum::http::{Method, StatusCode};
use hornero_core::{RouteInfo, Routes};
use serde_json::Value;
use utoipa::openapi::header::Header;
use utoipa::openapi::path::{HttpMethod, Operation, Parameter, ParameterBuilder, ParameterIn};
use utoipa::openapi::request_body::RequestBodyBuilder;
use utoipa::openapi::response::{Response, ResponseBuilder};
use utoipa::openapi::schema::{
    ArrayBuilder, ObjectBuilder, Schema, SchemaFormat, SchemaType, Type,
};
use utoipa::openapi::security::SecurityRequirement;
use utoipa::openapi::{
    Components, Content, Deprecated, Info, OpenApi, Paths, Ref, RefOr, Required, Tag,
};

use crate::__private::{
    BodyDoc, ControllerDoc, Nested, OperationDoc, RaisedDoc, ResponseDoc, RouteDoc, SchemaDoc,
};
use crate::config::OpenApiConfig;
use crate::errors::ErrorsDoc;
use crate::params::ParamsDescription;
use crate::rules;
use crate::security::{SecurityDoc, SecurityScheme};

/// The component name of hornero's error body.
const PROBLEM: &str = "ProblemDetails";
/// The component name of a 422's body, whose `errors` are `FieldError`s.
const VALIDATION_PROBLEM: &str = "ValidationProblem";
const FIELD_ERROR: &str = "FieldError";
const PROBLEM_JSON: &str = "application/problem+json";

/// Builds the OpenAPI document for `routes`, the route table from [`Hornero::routes`] (before
/// starting) or [`App::routes`] (after), without serving it: for writing `openapi.json` in a
/// build step or checking it in a test.
///
/// What could not be inferred, such as a body type that does not implement `ToSchema`, is
/// logged as a `tracing` warning; [`warnings`] returns the same list.
///
/// [`Hornero::routes`]: hornero_core::Hornero::routes
/// [`App::routes`]: hornero_core::App::routes
pub fn document(routes: &Routes, config: &OpenApiConfig) -> OpenApi {
    let (openapi, warnings) = build(routes, config);
    for warning in warnings {
        tracing::warn!(target: "hornero_openapi", "{warning}");
    }
    openapi
}

/// What [`document`] could not infer from `routes`, one message per problem, each naming the
/// route. Empty when every route is fully documented, which makes a useful test assertion.
pub fn warnings(routes: &Routes, config: &OpenApiConfig) -> Vec<String> {
    build(routes, config).1
}

fn build(routes: &Routes, config: &OpenApiConfig) -> (OpenApi, Vec<String>) {
    let mut builder = Builder::default();
    for route in routes {
        if config.includes(route) {
            builder.route(route);
        }
    }
    builder.finish(config)
}

#[derive(Default)]
struct Builder {
    paths: Paths,
    schemas: BTreeMap<String, RefOr<Schema>>,
    security_schemes: BTreeMap<String, SecurityScheme>,
    /// Tags in the order routes first use them.
    tags: Vec<String>,
    problem: bool,
    validation_problem: bool,
    /// The validation rules of the body types, added to their schemas once all are known.
    rules: Vec<Nested>,
    warnings: Vec<String>,
}

impl Builder {
    fn route(&mut self, route: &RouteInfo) {
        let controller = route.meta::<ControllerDoc>().copied();
        let mut doc = route
            .meta::<RouteDoc>()
            .map(RouteDoc::operation)
            .unwrap_or_default();
        if doc.excluded || controller.is_some_and(|controller| controller.excluded) {
            return;
        }
        if let Some(shared) = controller.and_then(|controller| controller.responses) {
            let mut controller_doc = OperationDoc::default();
            shared(&mut controller_doc);
            for response in controller_doc.responses {
                // A success status the handler documents itself is the handler's; error
                // descriptions are merged.
                let own_success = response.status < 400
                    && doc
                        .responses
                        .iter()
                        .any(|own| own.status == response.status);
                if !own_success {
                    doc.responses.push(response);
                }
            }
            doc.raised.extend(controller_doc.raised);
        }
        let label = format!(
            "{} {} ({}::{})",
            route.method(),
            route.path(),
            route.controller(),
            route.handler()
        );
        let Some(method) = http_method(route.method()) else {
            self.warn(
                &label,
                "OpenAPI cannot describe a custom HTTP method, so the route is left out",
            );
            return;
        };

        let mut operation = Operation::new();
        operation.operation_id = Some(format!("{}_{}", route.controller(), route.handler()));
        let tags = doc
            .tags
            .clone()
            .or_else(|| {
                controller
                    .and_then(|c| c.tags)
                    .map(|tags| tags.iter().map(|t| (*t).to_owned()).collect())
            })
            .unwrap_or_else(|| vec![default_tag(route.controller())]);
        for tag in &tags {
            if !self.tags.contains(tag) {
                self.tags.push(tag.clone());
            }
        }
        operation.tags = Some(tags);
        operation.summary = doc.summary.clone();
        operation.description = doc.description.clone();
        if doc.deprecated {
            operation.deprecated = Some(Deprecated::True);
        }

        self.rules.append(&mut doc.rules);
        let (template, names) = path_template(route.path());
        let parameters = self.parameters(&label, &names, &doc, route);
        if !parameters.is_empty() {
            operation.parameters = Some(parameters.into_iter().map(RefOr::T).collect());
        }
        let OperationDoc {
            body,
            returns,
            created,
            unrecognized_return,
            responses,
            raised,
            fallible,
            validated,
            ..
        } = doc;
        if let Some(body) = body {
            let required = if body.required {
                Required::True
            } else {
                Required::False
            };
            let content = self.content(&label, body);
            operation.request_body = Some(RefOr::T(
                RequestBodyBuilder::new()
                    .content(content.0, content.1)
                    .required(Some(required))
                    .build(),
            ));
        }

        let (successes, errors): (Vec<ResponseDoc>, Vec<ResponseDoc>) = responses
            .into_iter()
            .partition(|response| response.status < 400);
        let inferred = returns.map(|body| self.content(&label, body));
        let default_success = if created { 201 } else { 200 };
        let explicit_success = successes
            .iter()
            .any(|response| (200..300).contains(&response.status));
        // The first success response, 204 aside, that is left without a body.
        let mut bodiless = None;
        let mut documented = BTreeMap::new();
        if !explicit_success {
            if inferred.is_none() {
                bodiless = Some(default_success);
            }
            documented.insert(default_success, (reason(default_success), inferred.clone()));
        }
        for explicit in successes {
            let status = explicit.status;
            let content = match explicit.body {
                Some(body) => Some(self.content(&label, body)),
                None if (200..300).contains(&status) && status != 204 => {
                    if inferred.is_none() {
                        bodiless.get_or_insert(status);
                    }
                    inferred.clone()
                }
                None => None,
            };
            let description = explicit.description.unwrap_or_else(|| reason(status));
            documented.insert(status, (description, content));
        }
        for (status, (description, content)) in documented {
            // `Created<T>` sets `Location` on its 201, however it is described.
            let location = created && status == 201;
            operation.responses.responses.insert(
                status.to_string(),
                response(&description, content, location),
            );
        }
        // A body the signature hides: `#[routes]` only reads the syntax, so an alias or an
        // opaque type would otherwise lose it without a word.
        if let (Some(ty), Some(status)) = (unrecognized_return, bodiless) {
            self.warn(
                &label,
                &format!(
                    "the return type `{ty}` is not recognized, so the {status} response has no body; spell out `Json<T>` in the signature, or add `#[api_response({status}, body = T)]`"
                ),
            );
        }

        for raised in &raised {
            let mapped = route
                .filters()
                .iter()
                .any(|filter| filter.error_type() == Some(raised.type_id));
            if !mapped {
                self.warn(
                    &label,
                    &format!(
                        "the route raises `{0}`, but none of its exception filters maps it, so it answers 500; register `AppFilter<StatusFilter<{0}>>`",
                        raised.type_name
                    ),
                );
            }
        }
        let error_responses = self.error_responses(&label, route, errors, raised, validated);
        for (status, (description, content)) in error_responses {
            operation.responses.responses.insert(
                status.to_string(),
                response(&description, Some(content), false),
            );
        }
        if fallible {
            let content = Some(self.problem());
            operation
                .responses
                .responses
                .entry("default".into())
                .or_insert_with(|| response("Error", content, false));
        }

        operation.security = self.security(route);
        self.paths
            .add_path_operation(template, vec![method], operation);
    }

    /// Path parameters in path order, then query parameters in handler order. A path parameter the
    /// handler does not describe is taken from the guards and extractors of the route that
    /// describe it with `ApiParams`, else documented as a string, with a warning when `#[routes]`
    /// described the handler (a hand-written route cannot say more).
    fn parameters(
        &mut self,
        label: &str,
        names: &[String],
        doc: &OperationDoc,
        route: &RouteInfo,
    ) -> Vec<Parameter> {
        let mut path: Vec<Option<Parameter>> = vec![None; names.len()];
        let mut query: Vec<Parameter> = Vec::new();

        if !doc.path.is_empty() && doc.path.len() != names.len() {
            self.warn(
                label,
                &format!(
                    "the handler extracts {} path parameter(s), but the path has {}",
                    doc.path.len(),
                    names.len()
                ),
            );
        }
        for (slot, (name, schema)) in path
            .iter_mut()
            .zip(names.iter().zip(doc.path.iter().cloned()))
        {
            let schema = self.absorb(label, schema);
            *slot = Some(path_parameter(name, schema));
        }

        for params in &doc.params {
            self.register_all(label, &params.components, &params.warnings);
            for param in &params.params {
                match param.parameter_in {
                    ParameterIn::Path => match names.iter().position(|name| *name == param.name) {
                        Some(index) => path[index] = Some(param.clone()),
                        None => self.warn(
                            label,
                            &format!(
                                "path parameter `{}` does not appear in the path",
                                param.name
                            ),
                        ),
                    },
                    _ => query.push(param.clone()),
                }
            }
        }

        // What the route's guards and extractors read, where the handler says nothing: the whole
        // parameter, or its description when the handler extracts it undescribed (a tuple
        // `Path<(i32, i32)>`, say).
        let fill = |own: &mut Parameter, param: Parameter| {
            if own.description.is_none() {
                own.description = param.description;
            }
        };
        for enhancer in route.guards().iter().chain(route.extractors()) {
            let Some(described) = enhancer.meta::<ParamsDescription>() else {
                continue;
            };
            for param in (described.params)() {
                match param.parameter_in {
                    ParameterIn::Path => {
                        if let Some(index) = names.iter().position(|name| *name == param.name) {
                            match &mut path[index] {
                                Some(own) => fill(own, param),
                                slot @ None => *slot = Some(param),
                            }
                        }
                    }
                    _ => match query.iter_mut().find(|own| own.name == param.name) {
                        Some(own) => fill(own, param),
                        None => query.push(param),
                    },
                }
            }
        }

        let described = route.meta::<RouteDoc>().is_some();
        let string = || -> RefOr<Schema> { ObjectBuilder::new().schema_type(Type::String).into() };
        let mut parameters = Vec::with_capacity(path.len() + query.len());
        for (param, name) in path.into_iter().zip(names) {
            let param = param.unwrap_or_else(|| {
                if described {
                    self.warn(
                        label,
                        &format!(
                            "nothing describes the path parameter `{name}`, so it is documented as a string; extract it with `Path<..>`, or describe it on the guard or extractor that reads it with `ApiParams`"
                        ),
                    );
                }
                path_parameter(name, string())
            });
            parameters.push(param);
        }
        parameters.extend(query);
        parameters
    }

    /// The error responses of a route, by status, merging what each source says: the route's own
    /// `#[api_response]`s, the handler's before the controller's (`replace` keeps out the
    /// descriptions inferred after them), `#[raises]`, `Valid<..>`, then the guards, extractors and
    /// filters documenting `ApiErrors`, in the order they run or are tried.
    ///
    /// A 422 without a body of its own is a `ValidationProblem` when what answers it always lists
    /// `FieldError`s (`Valid<..>`, a raised `#[status(422, details)]`), and a `ProblemDetails`
    /// when anything else may answer it too.
    fn error_responses(
        &mut self,
        label: &str,
        route: &RouteInfo,
        explicit: Vec<ResponseDoc>,
        raised: Vec<RaisedDoc>,
        validated: bool,
    ) -> BTreeMap<u16, (String, (String, Content))> {
        #[derive(Default)]
        struct Merged {
            descriptions: Vec<String>,
            body: Option<(String, Content)>,
            replaced: bool,
            /// Some source answers with `FieldError`s in `errors`.
            field_errors: bool,
            /// Some source answers with something else, or nobody knows what.
            other: bool,
        }
        impl Merged {
            fn describe(&mut self, description: &str) {
                if !self.replaced && !self.descriptions.iter().any(|d| d == description) {
                    self.descriptions.push(description.to_owned());
                }
            }
        }

        let mut merged: BTreeMap<u16, Merged> = BTreeMap::new();
        for response in explicit {
            let entry = merged.entry(response.status).or_default();
            // The handler's `replace` keeps the controller's description out too; the controller's
            // keeps the handler's own, which come first.
            if entry.replaced {
                continue;
            }
            if let Some(description) = &response.description {
                entry.describe(description);
            }
            if let Some(body) = response.body
                && entry.body.is_none()
            {
                entry.body = Some(self.content(label, body));
            }
            entry.replaced = response.replace;
        }
        for variant in raised.into_iter().flat_map(|raised| raised.statuses) {
            let entry = merged.entry(variant.status).or_default();
            if let Some(description) = variant.description {
                entry.describe(description);
            }
            // The derive requires a 422's `details` to be `Vec<FieldError>`.
            if variant.details {
                entry.field_errors = true;
            } else {
                entry.other = true;
            }
        }
        if validated {
            let entry = merged.entry(422).or_default();
            entry.describe("The request failed validation");
            entry.field_errors = true;
        }
        let enhancers = route
            .guards()
            .iter()
            .chain(route.extractors())
            .chain(route.filters());
        for enhancer in enhancers {
            let Some(errors) = enhancer.meta::<ErrorsDoc>() else {
                continue;
            };
            for (status, description) in (errors.responses)(route) {
                let entry = merged.entry(status).or_default();
                entry.describe(description);
                entry.other = true;
            }
        }

        merged
            .into_iter()
            .map(|(status, merged)| {
                let description = match merged.descriptions.as_slice() {
                    [] => reason(status),
                    [one] => one.clone(),
                    many => many
                        .iter()
                        .map(|description| format!("- {description}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                let body = merged.body.unwrap_or_else(|| {
                    if status == 422 && merged.field_errors && !merged.other {
                        self.validation_problem()
                    } else {
                        self.problem()
                    }
                });
                (status, (description, body))
            })
            .collect()
    }

    fn content(&mut self, label: &str, body: BodyDoc) -> (String, Content) {
        let schema = self.absorb(label, body.schema);
        (body.content_type, Content::new(Some(schema)))
    }

    fn problem(&mut self) -> (String, Content) {
        self.problem = true;
        (
            PROBLEM_JSON.to_owned(),
            Content::new(Some(Ref::from_schema_name(PROBLEM))),
        )
    }

    fn validation_problem(&mut self) -> (String, Content) {
        self.validation_problem = true;
        (
            PROBLEM_JSON.to_owned(),
            Content::new(Some(Ref::from_schema_name(VALIDATION_PROBLEM))),
        )
    }

    /// The security requirement of every guard and extractor on `route` that describes a scheme
    /// and requires it there: all of them must be met, so enhancers sharing a scheme require the
    /// scopes of each.
    fn security(&mut self, route: &RouteInfo) -> Option<Vec<SecurityRequirement>> {
        let mut required: Vec<(&str, Vec<String>)> = Vec::new();
        for enhancer in route.guards().iter().chain(route.extractors()) {
            let Some(security) = enhancer.meta::<SecurityDoc>() else {
                continue;
            };
            if !(security.required)(route) {
                continue;
            }
            let (name, scheme) = (security.scheme)();
            match self.security_schemes.get(name) {
                None => {
                    self.security_schemes.insert(name.to_owned(), scheme);
                }
                Some(existing) if *existing == scheme => {}
                Some(_) => {
                    let message = format!(
                        "`{}` describes a security scheme named `{name}` that differs from the one already registered under that name; the first one is kept",
                        enhancer.name()
                    );
                    self.push_warning(message);
                }
            }
            let scopes = (security.scopes)(route);
            match required.iter_mut().find(|(existing, _)| *existing == name) {
                Some((_, merged)) => {
                    for scope in scopes {
                        if !merged.contains(&scope) {
                            merged.push(scope);
                        }
                    }
                }
                None => required.push((name, scopes)),
            }
        }
        let requirement = required.into_iter().fold(
            None,
            |requirement: Option<SecurityRequirement>, (name, scopes)| {
                Some(match requirement {
                    None => SecurityRequirement::new(name, scopes),
                    Some(requirement) => requirement.add(name, scopes),
                })
            },
        )?;
        Some(vec![requirement])
    }

    fn absorb(&mut self, label: &str, doc: SchemaDoc) -> RefOr<Schema> {
        self.register_all(label, &doc.components, &doc.warnings);
        doc.schema
    }

    fn register_all(
        &mut self,
        label: &str,
        components: &[(String, RefOr<Schema>)],
        warnings: &[String],
    ) {
        for (name, schema) in components {
            self.register(name, schema);
        }
        for warning in warnings {
            self.warn(label, warning);
        }
    }

    fn register(&mut self, name: &str, schema: &RefOr<Schema>) {
        match self.schemas.get(name) {
            None => {
                self.schemas.insert(name.to_owned(), schema.clone());
            }
            Some(existing) if existing == schema => {}
            Some(_) => self.push_warning(format!(
                "two different schemas are named `{name}`; the first one is kept. Rename one with `#[schema(as = ...)]`"
            )),
        }
    }

    fn warn(&mut self, label: &str, message: &str) {
        self.push_warning(format!("{label}: {message}"));
    }

    fn push_warning(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    fn finish(mut self, config: &OpenApiConfig) -> (OpenApi, Vec<String>) {
        for add in &config.schemas {
            let mut components = Vec::new();
            add(&mut components);
            for (name, schema) in &components {
                self.register(name, schema);
            }
        }
        if self.problem {
            self.register(PROBLEM, &problem_schema());
        }
        if self.validation_problem {
            self.register(VALIDATION_PROBLEM, &validation_problem_schema());
            self.register(FIELD_ERROR, &field_error_schema());
        }
        let (mut applied, mut warnings) = (Vec::new(), Vec::new());
        for nested in std::mem::take(&mut self.rules) {
            rules::apply_to_component(&mut self.schemas, nested, &mut applied, &mut warnings);
        }
        for warning in warnings {
            self.push_warning(warning);
        }

        let mut info = Info::new(config.title.clone(), config.version.clone());
        info.description = config.description.clone();
        let mut openapi = OpenApi::new(info, std::mem::take(&mut self.paths));
        if !config.servers.is_empty() {
            openapi.servers = Some(config.servers.clone());
        }

        let mut tags = config.tags.clone();
        for name in &self.tags {
            if !tags.iter().any(|tag| tag.name == *name) {
                tags.push(Tag::new(name));
            }
        }
        if !tags.is_empty() {
            openapi.tags = Some(tags);
        }

        if !self.schemas.is_empty() || !self.security_schemes.is_empty() {
            let mut components = Components::new();
            components.schemas = std::mem::take(&mut self.schemas);
            components.security_schemes = std::mem::take(&mut self.security_schemes)
                .into_iter()
                .map(|(name, scheme)| (name, RefOr::T(scheme.into_inner())))
                .collect();
            openapi.components = Some(components);
        }

        for modify in &config.modifiers {
            modify(&mut openapi);
        }
        self.check_references(&openapi);
        (openapi, self.warnings)
    }

    /// Warns about `$ref`s to schemas that are not in `components.schemas`, which happens when a
    /// parameter type from `IntoParams` refers to a type no handler mentions.
    fn check_references(&mut self, openapi: &OpenApi) {
        let Ok(value) = serde_json::to_value(openapi) else {
            return;
        };
        let defined = &value["components"]["schemas"];
        let mut missing = Vec::new();
        collect_references(&value, &mut |reference| {
            if let Some(name) = reference.strip_prefix("#/components/schemas/")
                && defined.get(name).is_none()
                && !missing.iter().any(|m| m == name)
            {
                missing.push(name.to_owned());
            }
        });
        for name in missing {
            self.push_warning(format!(
                "the schema `{name}` is referenced but not defined; add it with `OpenApiConfig::schema::<{name}>()`"
            ));
        }
    }
}

fn collect_references(value: &Value, found: &mut impl FnMut(&str)) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                match (key.as_str(), value) {
                    ("$ref", Value::String(reference)) => found(reference),
                    _ => collect_references(value, found),
                }
            }
        }
        Value::Array(items) => items
            .iter()
            .for_each(|item| collect_references(item, found)),
        _ => {}
    }
}

/// A response; `location` adds the `Location` header of a `Created<T>`.
fn response(
    description: &str,
    content: Option<(String, Content)>,
    location: bool,
) -> RefOr<Response> {
    let mut builder = ResponseBuilder::new().description(description);
    if let Some((content_type, content)) = content {
        builder = builder.content(content_type, content);
    }
    if location {
        let mut header = Header::new(ObjectBuilder::new().schema_type(Type::String));
        header.description = Some("The URL of the created resource".into());
        builder = builder.header("Location", header);
    }
    builder.build().into()
}

fn path_parameter(name: &str, schema: RefOr<Schema>) -> Parameter {
    ParameterBuilder::new()
        .name(name)
        .parameter_in(ParameterIn::Path)
        .required(Required::True)
        .schema(Some(schema))
        .build()
}

fn http_method(method: &Method) -> Option<HttpMethod> {
    Some(match *method {
        Method::GET => HttpMethod::Get,
        Method::POST => HttpMethod::Post,
        Method::PUT => HttpMethod::Put,
        Method::DELETE => HttpMethod::Delete,
        Method::PATCH => HttpMethod::Patch,
        Method::HEAD => HttpMethod::Head,
        Method::OPTIONS => HttpMethod::Options,
        Method::TRACE => HttpMethod::Trace,
        _ => return None,
    })
}

/// `TodoController` is tagged `Todo`.
fn default_tag(controller: &str) -> String {
    match controller.strip_suffix("Controller") {
        Some(stem) if !stem.is_empty() => stem.to_owned(),
        _ => controller.to_owned(),
    }
}

fn reason(status: u16) -> String {
    StatusCode::from_u16(status)
        .ok()
        .and_then(|status| status.canonical_reason())
        .unwrap_or("Response")
        .to_owned()
}

/// Turns an axum path into an OpenAPI path template and its parameter names:
/// `/files/{*rest}` becomes `/files/{rest}` with `["rest"]`.
fn path_template(path: &str) -> (String, Vec<String>) {
    let mut template = String::with_capacity(path.len());
    let mut names = Vec::new();
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                template.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                template.push('}');
            }
            '{' => {
                let mut name: String = chars.by_ref().take_while(|c| *c != '}').collect();
                if let Some(stripped) = name.strip_prefix('*') {
                    name = stripped.to_owned();
                }
                template.push('{');
                template.push_str(&name);
                template.push('}');
                names.push(name);
            }
            c => template.push(c),
        }
    }
    (template, names)
}

/// The body of every hornero error response, as `HttpError::to_problem` renders it.
fn problem_schema() -> RefOr<Schema> {
    problem_object(
        "An RFC 9457 problem details object: the body of every error response.",
        ObjectBuilder::new()
            .schema_type(SchemaType::AnyValue)
            .description(Some(
                "Details, if any; for a validation failure, a list of `FieldError`s.",
            ))
            .into(),
    )
    .into()
}

/// The body of a 422, as `HttpError::validation` renders it.
fn validation_problem_schema() -> RefOr<Schema> {
    problem_object(
        "A problem details object for a request that failed validation, listing every field at fault.",
        ArrayBuilder::new()
            .items(Ref::from_schema_name(FIELD_ERROR))
            .description(Some("What is wrong with each field."))
            .into(),
    )
    .required("errors")
    .into()
}

/// One entry of a validation failure's `errors`, as `hornero::FieldError` serializes.
fn field_error_schema() -> RefOr<Schema> {
    let string = |description: &str| {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .description(Some(description))
    };
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .description(Some("A field a request fails on."))
        .property(
            "path",
            string("Where the field is, with dots and indices (`split.shares[1].amount`); empty for the input as a whole."),
        )
        .property("message", string("What is wrong with it."))
        .required("path")
        .required("message")
        .into()
}

fn problem_object(description: &str, errors: RefOr<Schema>) -> ObjectBuilder {
    let string = |description: &str| {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .description(Some(description))
    };
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .description(Some(description))
        .property("type", string("A URI identifying the problem type; `about:blank` when the status code says it all."))
        .property("title", string("The status code's reason phrase."))
        .property(
            "status",
            ObjectBuilder::new()
                .schema_type(Type::Integer)
                .format(Some(SchemaFormat::Custom("int32".into())))
                .description(Some("The HTTP status code.")),
        )
        .property("detail", string("What went wrong in this occurrence."))
        .property("errors", errors)
        .required("type")
        .required("title")
        .required("status")
        .required("detail")
}

#[cfg(test)]
mod tests {
    use super::{default_tag, path_template};

    #[test]
    fn path_templates_drop_the_wildcard_marker() {
        assert_eq!(
            path_template("/todos/{id}"),
            ("/todos/{id}".to_owned(), vec!["id".to_owned()])
        );
        assert_eq!(
            path_template("/files/{dir}/{*rest}"),
            (
                "/files/{dir}/{rest}".to_owned(),
                vec!["dir".to_owned(), "rest".to_owned()]
            )
        );
    }

    #[test]
    fn controllers_are_tagged_by_their_name() {
        assert_eq!(default_tag("TodoController"), "Todo");
        assert_eq!(default_tag("Controller"), "Controller");
        assert_eq!(default_tag("Health"), "Health");
    }
}
