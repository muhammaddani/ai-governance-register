#![deny(unsafe_op_in_unsafe_fn)]

pub mod fixtures;
pub mod model;

#[cfg(target_arch = "wasm32")]
mod sandbox;
