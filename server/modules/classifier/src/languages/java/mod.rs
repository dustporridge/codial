mod contracts;
mod driver;
mod implementations;
mod resources;

const POLICY: implementations::ImplementationPolicy = implementations::ImplementationPolicy {
    matches: frameworks::spring::beans::bean_name_matches,
    preferred: frameworks::spring::beans::primary,
};
mod frameworks;
mod resolution;
mod rules;
mod syntax;
use driver::Driver;
use syntax::{java, JavaImpl};
pub(super) const FAMILY: super::Family = super::Family {
    driver: &Driver,
    frameworks: &[&frameworks::mybatis::MyBatis, &frameworks::spring::Spring],
};
