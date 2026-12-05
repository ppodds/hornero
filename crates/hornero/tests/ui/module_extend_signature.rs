use hornero::prelude::*;

/// `extend` takes `&mut ModuleDef`.
fn mounts(_m: &ModuleDef) {}

#[module(extend = mounts)]
struct AppModule;

fn main() {}
