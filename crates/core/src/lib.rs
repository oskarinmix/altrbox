//! Tipos, interfaces y reglas puras. Sin red, disco ni base de datos.

pub mod error;
#[cfg(feature = "fakes")]
pub mod fakes;
pub mod label;
pub mod ports;
pub mod rules;
pub mod sender;
#[cfg(feature = "fakes")]
pub mod store_contract;
pub mod types;

pub use error::{AltrboxError, ErrorCode, Result};
pub use ports::*;
pub use types::*;
