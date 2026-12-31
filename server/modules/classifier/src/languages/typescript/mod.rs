mod chains;
mod driver;
mod frameworks;
mod http;
mod relations;
mod resolution;
mod rules;
mod syntax;
use driver::Driver;
use syntax::{constant, frontend, route_path, typescript_fields};
pub(super) const FAMILY: super::Family = super::Family {
    driver: &Driver,
    frameworks: &[
        &frameworks::Web,
        &frameworks::react::React,
        &frameworks::vite::Vite,
        &frameworks::vue::Vue,
        &frameworks::angular::Angular,
        &frameworks::svelte::Svelte,
        &frameworks::node::NodeApi("next"),
        &frameworks::node::NodeApi("nestjs"),
        &frameworks::node::NodeApi("express"),
        &frameworks::node::NodeApi("fastify"),
        &frameworks::node::NodeApi("hono"),
        &frameworks::node::NodeApi("koa"),
        &frameworks::node::NodeApi("trpc"),
        &frameworks::node::NodeApi("electron"),
        &frameworks::node::NodeApi("react-native"),
        &frameworks::node::NodeApi("prisma"),
        &frameworks::node::NodeApi("drizzle"),
        &frameworks::node::NodeApi("typeorm"),
        &frameworks::node::NodeApi("knex"),
    ],
};
