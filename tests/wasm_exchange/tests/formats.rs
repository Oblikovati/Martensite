//! Every exchange format from and to memory in wasm32, where no file system exists (#689). The tests
//! are those that each toolkit also runs natively.
#![cfg(target_arch = "wasm32")]

#[path = "../../../crates/martensite-tkprim/tests/brep_memory_exchange.rs"]
mod brep;
#[path = "../../../crates/martensite-tkdegltf/tests/memory_exchange.rs"]
mod gltf;
#[path = "../../../crates/martensite-tkdeiges/tests/memory_exchange.rs"]
mod iges;
#[path = "../../../crates/martensite-tkdeobj/tests/memory_exchange.rs"]
mod obj;
#[path = "../../../crates/martensite-tkdeply/tests/memory_exchange.rs"]
mod ply;
#[path = "../../../crates/martensite-tkdestep/tests/memory_exchange.rs"]
mod step;
#[path = "../../../crates/martensite-tkdestl/tests/memory_exchange.rs"]
mod stl;
#[path = "../../../crates/martensite-tkde3mf/tests/memory_exchange.rs"]
mod threemf;
