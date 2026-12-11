use hornero::prelude::*;

#[derive(Debug, ErrorStatus)]
enum TodoError {
    #[status(404)]
    NotFound,
    Storage,
}

impl std::fmt::Display for TodoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("todo error")
    }
}

impl std::error::Error for TodoError {}

fn main() {}
