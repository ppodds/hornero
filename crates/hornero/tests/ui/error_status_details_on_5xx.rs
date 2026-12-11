use hornero::prelude::*;

// A 5xx sends nothing of the error, so it cannot send a field.
#[derive(Debug, ErrorStatus)]
enum TodoError {
    #[status(404)]
    NotFound,
    #[status(500, details)]
    Storage(Vec<String>),
}

impl std::fmt::Display for TodoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("todo error")
    }
}

impl std::error::Error for TodoError {}

fn main() {}
