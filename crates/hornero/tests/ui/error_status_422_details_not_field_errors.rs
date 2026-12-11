use hornero::prelude::*;

// A 422 documents `FieldError`s, so its `details` must be them.
#[derive(Debug, ErrorStatus)]
enum TodoError {
    #[status(422, details)]
    Invalid(Vec<u32>),
}

impl std::fmt::Display for TodoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("todo error")
    }
}

impl std::error::Error for TodoError {}

fn main() {}
