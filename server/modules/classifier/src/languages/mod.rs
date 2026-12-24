//! The only place where language families are assembled.
use crate::analysis::core::traits::{FrameworkAnalyzer, LanguageDriver};
mod java;
mod python;
mod typescript;
pub(crate) struct Family {
    pub driver: &'static dyn LanguageDriver,
    pub frameworks: &'static [&'static dyn FrameworkAnalyzer],
}
pub(crate) static BUILTINS: &[Family] = &[java::FAMILY, python::FAMILY, typescript::FAMILY];
