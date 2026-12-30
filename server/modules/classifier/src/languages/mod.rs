//! The only place where language families are assembled.
use crate::analysis::core::traits::{FrameworkAnalyzer, LanguageDriver};
mod go;
mod java;
mod python;
mod rust;
mod typescript;
pub(crate) struct Family {
    pub driver: &'static dyn LanguageDriver,
    pub frameworks: &'static [&'static dyn FrameworkAnalyzer],
}
pub(crate) static BUILTINS: &[Family] = &[
    java::FAMILY,
    python::FAMILY,
    typescript::FAMILY,
    go::FAMILY,
    rust::FAMILY,
];
