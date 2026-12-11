use hornero::prelude::*;

#[derive(Debug, ErrorStatus)]
enum TodoError {
    #[status(404)]
    NotFound,
}

impl std::fmt::Display for TodoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("todo error")
    }
}

impl std::error::Error for TodoError {}

#[controller("/todos")]
struct TodoController;

#[routes]
impl TodoController {
    #[get("/{id}")]
    #[raises(TodoError::Missing)]
    async fn find(&self) -> &'static str {
        ""
    }
}

fn main() {}
