#![allow(unused_parens, unused_variables)]
//! `zrn_native_methods`: split out of the former single-file main.rs.

pub mod native_methods;

pub use native_methods::{Access, Dispatch, Fault, ProjectionError};
