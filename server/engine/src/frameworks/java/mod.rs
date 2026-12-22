pub(crate) mod mybatis;
pub(crate) mod spring;
use crate::syntax::{children, nodes, text};
use codial_domain::analysis::*;
use tree_sitter::Node;
fn table(args: &str, u: &mut CodeUnit) {
    if let Some(key) = args.split('"').nth(1).filter(|s| !s.is_empty()) {
        u.tables.push(TableRef {
            key: key.into(),
            via: "orm".into(),
            belong: "primary".into(),
        });
    }
}
fn entity_arguments(decl: Node, source: &str, u: &mut CodeUnit, names: &[&str]) {
    for child in children(decl) {
        if matches!(
            child.kind(),
            "superclass" | "super_interfaces" | "extends_interfaces"
        ) {
            for ty in nodes(child).filter(|n| {
                n.kind() == "type_identifier"
                    && !n.parent().is_some_and(|p| p.kind() == "type_arguments")
            }) {
                let super_name = text(ty, source);
                if names.contains(&super_name) {
                    if let Some(generic) = ty.parent().filter(|p| p.kind() == "generic_type") {
                        if let Some(args) = children(generic)
                            .into_iter()
                            .find(|c| c.kind() == "type_arguments")
                        {
                            // For ServiceImpl<Mapper, Entity>, entity is the 2nd type argument.
                            let arg_index = usize::from(super_name == "ServiceImpl");
                            let type_args: Vec<_> = children(args)
                                .into_iter()
                                .filter(|c| c.kind() == "type_identifier")
                                .collect();
                            if let Some(entity_node) = type_args.get(arg_index) {
                                let entity = text(*entity_node, source);
                                if !entity.is_empty()
                                    && !u.signals.entity_types.iter().any(|e| e == entity)
                                {
                                    u.signals.entity_types.push(entity.into());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
