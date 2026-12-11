use hornero::prelude::*;

// Statuses go on the variants.
#[derive(Debug, ErrorStatus)]
#[status(404)]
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

fn main() {}
