mod driver;
mod frameworks;
mod resolution;
mod rules;
mod syntax;
use driver::Driver;
use syntax::{flow, python, Extensions};
pub(super) const FAMILY: super::Family = super::Family {
    driver: &Driver,
    frameworks: &[
        &frameworks::fastapi::FastApi,
        &frameworks::django::Django,
        &frameworks::flask::Flask,
        &frameworks::celery::Celery,
        &frameworks::sqlalchemy::SqlAlchemy,
        &frameworks::pydantic::Pydantic,
        &frameworks::pytest::Pytest,
        &frameworks::Resources,
    ],
};
