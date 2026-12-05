use hornero::prelude::*;

// A second `layers` would replace the first, losing its layer.
#[module(layers = [], layers = [])]
struct AppModule;

fn main() {}
