#![forbid(unsafe_code)]
#[cfg(target_arch = "wasm32")]
mod runtime;
#[cfg(any(test, target_arch = "wasm32"))]
mod storage;
#[cfg(target_arch = "wasm32")]
pub use runtime::*;
