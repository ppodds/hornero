//! Where the document's error responses and parameters come from besides the handler's signature:
//! guards, `#[raises]` and `ErrorStatus` types, merged per status; and `Created<T>` answers.

use std::fmt;

use hornero::axum::extract::FromRequestParts;
use hornero::axum::http::StatusCode;
use hornero::openapi::{
    ApiErrors, ApiParams, ApiSecurity, IntoParams, OpenApiConfig, SecurityScheme, ToSchema,
    document, warnings,
};
use hornero::prelude::*;
use hornero::{FieldError, RouteInfo};
use hornero_testing::TestApp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn doc_of(routes: &hornero::Routes) -> Value {
    serde_json::to_value(document(routes, &OpenApiConfig::new("Tasks", "1.0"))).unwrap()
}

fn warnings_of(routes: &hornero::Routes) -> Vec<String> {
    warnings(routes, &OpenApiConfig::new("Tasks", "1.0"))
}

// --- the API -----------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
struct Task {
    id: u32,
}

/// Only documented: no route of the tests builds one.
#[derive(Debug, ErrorStatus)]
#[allow(dead_code)]
enum TaskError {
    #[status(404, description = "No such task")]
    NotFound(u32),
    #[status(423)]
    Locked,
    #[status(422, details, description = "The task is invalid")]
    Invalid(Vec<FieldError>),
    #[status(500)]
    Storage { reason: &'static str },
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("task error")
    }
}

impl std::error::Error for TaskError {}

/// What the runtime tests answer with.
#[derive(Debug, ErrorStatus)]
enum NoteError {
    #[status(404, description = "No such note")]
    NotFound(u32),
    #[status(422, details)]
    Invalid { fields: Vec<FieldError> },
    #[status(500)]
    Storage(String),
}

impl fmt::Display for NoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoteError::NotFound(id) => write!(f, "note {id} not found"),
            NoteError::Invalid { .. } => f.write_str("validation failed"),
            NoteError::Storage(reason) => write!(f, "storage failed: {reason}"),
        }
    }
}

impl std::error::Error for NoteError {}

struct Public;

#[derive(Clone)]
struct User;

/// Authenticates every route but the public ones.
#[derive(Injectable)]
struct SessionGuard;

impl ProofGuard for SessionGuard {
    type Proof = User;

    fn applies(route: &RouteContext) -> bool {
        route.meta::<Public>().is_none()
    }

    async fn check(&self, _: &mut GuardContext<'_>) -> Result<User, HttpError> {
        Ok(User)
    }
}

impl ApiSecurity for SessionGuard {
    fn scheme() -> (&'static str, SecurityScheme) {
        ("session", SecurityScheme::api_key_cookie("id"))
    }
}

impl ApiErrors for SessionGuard {
    fn responses(_: &RouteInfo) -> Vec<(u16, &'static str)> {
        vec![(401, "Not logged in")]
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct ProjectPath {
    /// The project's id.
    project_id: u32,
}

/// Checks the project in the path exists.
#[derive(Injectable)]
struct ProjectGuard;

impl ProofGuard for ProjectGuard {
    type Proof = u32;

    async fn check(&self, ctx: &mut GuardContext<'_>) -> Result<u32, HttpError> {
        let Path(ProjectPath { project_id }) =
            Path::<ProjectPath>::from_request_parts(ctx.parts, &()).await?;
        Ok(project_id)
    }
}

impl ApiParams for ProjectGuard {
    type Params = ProjectPath;
}

impl ApiErrors for ProjectGuard {
    fn responses(_: &RouteInfo) -> Vec<(u16, &'static str)> {
        vec![(404, "No such project")]
    }
}

#[controller("/projects/{project_id}/tasks")]
#[guards(ProjectGuard)]
#[raises(TaskError::NotFound)]
struct TaskController;

#[routes]
impl TaskController {
    #[get("/")]
    async fn list(&self, project: Guarded<ProjectGuard>) -> Json<Vec<u32>> {
        Json(vec![*project])
    }

    #[post("/")]
    #[raises(TaskError::Invalid)]
    async fn create(&self) -> Result<Created<Task>, HttpError> {
        Ok(Created::child(1, Task { id: 1 }))
    }

    #[patch("/{id}")]
    #[raises(TaskError)]
    #[api_response(404, description = "No task has this id", replace)]
    async fn update(&self, Path((_, id)): Path<(u32, u32)>) -> Result<Json<Task>, HttpError> {
        Ok(Json(Task { id }))
    }
}

#[controller("/pages")]
#[meta(Public)]
struct PageController;

#[routes]
impl PageController {
    #[get("/{slug}")]
    async fn page(&self) -> &'static str {
        ""
    }
}

#[module(
    controllers = [TaskController, PageController],
    providers = [AppGuard<SessionGuard>, AppFilter<StatusFilter<TaskError>>],
)]
struct TaskModule;

fn task_document() -> Value {
    doc_of(&Hornero::new(TaskModule).routes().unwrap())
}

// --- error responses ---------------------------------------------------------------------------

#[test]
fn guards_document_their_errors_where_they_apply() {
    let doc = task_document();
    let list = &doc["paths"]["/projects/{project_id}/tasks"]["get"]["responses"];
    assert_eq!(list["401"]["description"], "Not logged in");
    assert_eq!(
        list["401"]["content"]["application/problem+json"]["schema"]["$ref"],
        "#/components/schemas/ProblemDetails"
    );

    // `SessionGuard` does not apply to the public pages: no 401, no security.
    let page = &doc["paths"]["/pages/{slug}"]["get"];
    assert!(page["responses"]["401"].is_null(), "{page}");
    assert!(page["security"].is_null(), "{page}");
}

#[test]
fn descriptions_of_one_status_are_merged_in_order() {
    let doc = task_document();
    // `#[raises]` on the controller, then the guard.
    let list = &doc["paths"]["/projects/{project_id}/tasks"]["get"]["responses"];
    assert_eq!(
        list["404"]["description"],
        "- No such task\n- No such project"
    );
    // `replace` keeps the handler's own description alone.
    let update = &doc["paths"]["/projects/{project_id}/tasks/{id}"]["patch"]["responses"];
    assert_eq!(update["404"]["description"], "No task has this id");
}

#[test]
fn raises_documents_the_statuses_of_error_types() {
    let doc = task_document();
    let create = &doc["paths"]["/projects/{project_id}/tasks"]["post"]["responses"];
    assert_eq!(create["422"]["description"], "The task is invalid");
    assert_eq!(
        create["422"]["content"]["application/problem+json"]["schema"]["$ref"],
        "#/components/schemas/ValidationProblem"
    );
    assert!(create["423"].is_null(), "only the variants named: {create}");

    // A whole type: every 4xx, described by its reason phrase when the variant has no
    // description; never its 5xx.
    let update = &doc["paths"]["/projects/{project_id}/tasks/{id}"]["patch"]["responses"];
    assert_eq!(update["423"]["description"], "Locked");
    assert_eq!(update["422"]["description"], "The task is invalid");
    assert!(update["500"].is_null(), "{update}");
}

#[test]
fn raising_an_error_no_filter_maps_is_a_warning() {
    #[module(controllers = [TaskController], providers = [AppGuard<SessionGuard>])]
    struct Unmapped;

    let routes = Hornero::new(Unmapped).routes().unwrap();
    let warnings = warnings_of(&routes);
    assert_eq!(warnings.len(), 3, "{warnings:#?}");
    assert!(
        warnings[0].contains("raises `TaskError`, but none of its exception filters maps it"),
        "{warnings:#?}"
    );
    assert!(warnings[0].contains("AppFilter<StatusFilter<TaskError>>"));
}

mod errors {
    use super::*;

    /// A 422 without `details`: its problem has no `errors`.
    #[derive(Debug, ErrorStatus)]
    #[allow(dead_code)]
    pub enum ImportError {
        #[status(422, description = "The file is not a CSV")]
        Rejected,
        #[status(409, description = "Imported already")]
        Duplicate,
    }

    impl fmt::Display for ImportError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("import error")
        }
    }

    impl std::error::Error for ImportError {}
}

/// Answers some 422 nobody can tell the shape of.
#[derive(Injectable)]
struct CsvGuard;

impl Guard for CsvGuard {
    async fn can_activate(&self, _: &mut GuardContext<'_>) -> Result<(), HttpError> {
        Ok(())
    }
}

impl ApiErrors for CsvGuard {
    fn responses(_: &RouteInfo) -> Vec<(u16, &'static str)> {
        vec![(422, "Not a CSV upload")]
    }
}

#[controller("/imports")]
#[api_response(409, description = "Something is being imported", replace)]
struct ImportController;

#[routes]
impl ImportController {
    // A whole type named by its path: a module before it, so not a variant.
    #[post("/")]
    #[raises(errors::ImportError)]
    #[api_response(409, description = "This file was imported")]
    async fn import(&self) -> StatusCode {
        StatusCode::NO_CONTENT
    }

    // A variant named by its full path.
    #[post("/check")]
    #[raises(crate::errors::ImportError::Rejected)]
    async fn check(&self) -> StatusCode {
        StatusCode::NO_CONTENT
    }

    #[post("/tasks")]
    #[raises(TaskError::Invalid)]
    async fn tasks(&self) -> StatusCode {
        StatusCode::NO_CONTENT
    }

    #[post("/guarded")]
    #[guards(CsvGuard)]
    #[raises(TaskError::Invalid)]
    async fn guarded(&self) -> StatusCode {
        StatusCode::NO_CONTENT
    }
}

#[module(
    controllers = [ImportController],
    providers = [
        AppFilter<StatusFilter<errors::ImportError>>,
        AppFilter<StatusFilter<TaskError>>,
    ],
)]
struct ImportModule;

fn import_document() -> Value {
    doc_of(&Hornero::new(ImportModule).routes().unwrap())
}

#[test]
fn raises_takes_paths_to_types_and_variants() {
    let doc = import_document();
    let import = &doc["paths"]["/imports"]["post"]["responses"];
    assert_eq!(import["422"]["description"], "The file is not a CSV");
    let check = &doc["paths"]["/imports/check"]["post"]["responses"];
    assert_eq!(check["422"]["description"], "The file is not a CSV");
}

#[test]
fn a_controller_replace_keeps_the_handler_own_description() {
    let doc = import_document();
    // The handler's own description, then the controller's; the raised one is kept out.
    let import = &doc["paths"]["/imports"]["post"]["responses"];
    assert_eq!(
        import["409"]["description"],
        "- This file was imported\n- Something is being imported"
    );
    let check = &doc["paths"]["/imports/check"]["post"]["responses"];
    assert_eq!(check["409"]["description"], "Something is being imported");
}

#[test]
fn a_422_is_a_validation_problem_only_when_it_lists_field_errors() {
    let doc = import_document();
    let schema = |path: &str| {
        doc["paths"][path]["post"]["responses"]["422"]["content"]["application/problem+json"]
            ["schema"]["$ref"]
            .clone()
    };
    // `#[status(422, details)]`: the problem lists `FieldError`s.
    assert_eq!(
        schema("/imports/tasks"),
        "#/components/schemas/ValidationProblem"
    );
    // A 422 without `details` has no `errors`.
    assert_eq!(
        schema("/imports/check"),
        "#/components/schemas/ProblemDetails"
    );
    // Something else may answer the 422 too.
    assert_eq!(
        schema("/imports/guarded"),
        "#/components/schemas/ProblemDetails"
    );
}

// --- parameters --------------------------------------------------------------------------------

#[test]
fn guards_describe_the_path_parameters_they_read() {
    let doc = task_document();
    let list = &doc["paths"]["/projects/{project_id}/tasks"]["get"]["parameters"];
    assert_eq!(
        list,
        &json!([{
            "name": "project_id",
            "in": "path",
            "description": "The project's id.",
            "required": true,
            "schema": { "type": "integer", "format": "int32", "minimum": 0 }
        }])
    );
    // A handler's own `Path` describes the rest; the guard fills in what it leaves out, such as
    // the description of a segment the handler's tuple extracts undescribed.
    let update = &doc["paths"]["/projects/{project_id}/tasks/{id}"]["patch"]["parameters"];
    assert_eq!(update[0]["name"], "project_id");
    assert_eq!(update[0]["description"], "The project's id.");
    assert_eq!(update[1]["name"], "id");
    assert_eq!(update[1]["schema"]["type"], "integer");
}

#[test]
fn undescribed_path_parameters_are_a_warning() {
    let routes = Hornero::new(TaskModule).routes().unwrap();
    assert_eq!(
        warnings_of(&routes),
        [
            "GET /pages/{slug} (PageController::page): nothing describes the path parameter `slug`, so it is documented as a string; extract it with `Path<..>`, or describe it on the guard or extractor that reads it with `ApiParams`"
        ]
    );
}

// --- `Created` ---------------------------------------------------------------------------------

#[test]
fn created_documents_a_201_with_its_location() {
    let doc = task_document();
    let create = &doc["paths"]["/projects/{project_id}/tasks"]["post"]["responses"];
    assert!(create["200"].is_null(), "{create}");
    assert_eq!(create["201"]["description"], "Created");
    assert_eq!(
        create["201"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/Task"
    );
    assert_eq!(
        create["201"]["headers"]["Location"]["schema"]["type"],
        "string"
    );
}

// --- the 422 body ------------------------------------------------------------------------------

/// The `ValidationProblem` schema lists exactly what `HttpError::validation` renders.
#[test]
fn the_validation_problem_schema_matches_what_hornero_renders() {
    let doc = task_document();
    let schemas = &doc["components"]["schemas"];
    let keys = |value: &Value| -> Vec<String> {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };

    let problem = HttpError::validation([FieldError::new("title", "is empty")]).to_problem();
    assert_eq!(
        keys(&schemas["ValidationProblem"]["properties"]),
        keys(&problem)
    );
    assert_eq!(
        keys(&schemas["FieldError"]["properties"]),
        keys(&problem["errors"][0])
    );
    let required = schemas["ValidationProblem"]["required"].as_array().unwrap();
    assert_eq!(required.len(), keys(&problem).len());
}

// --- `ErrorStatus` at runtime --------------------------------------------------------------------

#[controller("/notes")]
struct NoteController;

#[routes]
impl NoteController {
    #[get("/missing")]
    async fn missing(&self) -> Result<String, HttpError> {
        Err(NoteError::NotFound(7))?
    }

    #[post("/")]
    async fn invalid(&self) -> Result<String, HttpError> {
        Err(NoteError::Invalid {
            fields: vec![FieldError::new("body", "is empty")],
        })?
    }

    #[get("/broken")]
    async fn broken(&self) -> Result<String, HttpError> {
        Err(NoteError::Storage("disk full".into()))?
    }
}

#[module(controllers = [NoteController], providers = [AppFilter<StatusFilter<NoteError>>])]
struct NoteModule;

#[tokio::test]
async fn status_filters_answer_with_the_status_of_each_variant() {
    let app = TestApp::new(NoteModule).build().await.unwrap();
    let client = app.client();

    let missing: Value = client
        .get("/notes/missing")
        .await
        .assert_status(StatusCode::NOT_FOUND)
        .json();
    assert_eq!(missing["detail"], "note 7 not found");

    let invalid: Value = client
        .post("/notes")
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .json();
    assert_eq!(invalid["detail"], "validation failed");
    assert_eq!(
        invalid["errors"],
        json!([{ "path": "body", "message": "is empty" }])
    );

    // A 5xx keeps its message private.
    let broken: Value = client
        .get("/notes/broken")
        .await
        .assert_status(StatusCode::INTERNAL_SERVER_ERROR)
        .json();
    assert_eq!(broken["detail"], "internal server error");
}

#[test]
fn derived_statuses_list_every_variant() {
    assert_eq!(
        NoteError::statuses()
            .iter()
            .map(|v| (v.variant, v.status, v.description))
            .collect::<Vec<_>>(),
        [
            ("NotFound", 404, Some("No such note")),
            ("Invalid", 422, None),
            ("Storage", 500, None),
        ]
    );
}
