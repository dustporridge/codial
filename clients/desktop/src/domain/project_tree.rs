use crate::api::types::{CodeUnit, FactsSnapshot, WorkspaceProject};
use std::collections::{BTreeMap, HashMap};

pub const CATEGORY_ORDER: &[&str] = &[
    "entry",
    "function",
    "foundation",
    "support",
    "data",
    "unclassified",
];

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TreeInterfaceImplRef {
    pub unit_id: String,
    pub label: String,
    pub category: &'static str,
}

#[derive(Debug, Clone)]
pub struct TreeInterfaceRef {
    pub interface_id: String,
    pub name: String,
    pub methods: Vec<String>,
    pub implementations: Vec<TreeInterfaceImplRef>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TreeMethodItem {
    pub id: String,
    pub name: String,
    pub helper: bool,
    pub interface_method: Option<(String, String)>, // (interface_id, interface_method_name)
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TreeUnitNode {
    pub unit_id: String,
    pub label: String,
    pub file: String,
    pub category: &'static str,
    pub is_interface: bool,
    pub unimplemented: bool,
    pub interfaces: Vec<TreeInterfaceRef>,
    pub primary_methods: Vec<TreeMethodItem>,
    pub helper_methods: Vec<TreeMethodItem>,
}

#[derive(Debug, Clone)]
pub struct TreeCategoryBranch {
    pub category: &'static str,
    pub units: Vec<TreeUnitNode>,
}

#[derive(Debug, Clone)]
pub struct TreeProjectBranch {
    pub project_id: String,
    pub project_name: String,
    pub categories: Vec<TreeCategoryBranch>,
}

/// Builds the implementation-class-first project tree:
/// - Implementation classes are primary nodes (blue C icon) with associated interfaces (purple I badge & inline ◇).
/// - Interfaces that have local implementations are NOT shown as parent folders; they are attached to their impls.
/// - Standalone interfaces without local implementations (e.g. Mapper, FeignClient, or unimplemented contracts)
///   remain top-level interface nodes (purple I icon).
/// - Helper methods are separated for collapsible `内部方法 N` rendering.
pub fn build_project_tree(
    projects: &[WorkspaceProject],
    facts: &FactsSnapshot,
) -> Vec<TreeProjectBranch> {
    let unit_by_id: HashMap<&str, &CodeUnit> =
        facts.units.iter().map(|u| (u.id.as_str(), u)).collect();

    // Map interface_id -> all local implementations
    let mut iface_impls: HashMap<&str, Vec<TreeInterfaceImplRef>> = HashMap::new();
    for u in &facts.units {
        if u.is_java_interface() {
            continue;
        }
        for binding in &u.signals.service_contracts {
            if binding.interface_id.is_empty() {
                continue;
            }
            iface_impls
                .entry(binding.interface_id.as_str())
                .or_default()
                .push(TreeInterfaceImplRef {
                    unit_id: u.id.clone(),
                    label: u.display_name().to_string(),
                    category: u.tree_category(),
                });
        }
    }
    for impls in iface_impls.values_mut() {
        impls.sort_by(|a, b| a.label.cmp(&b.label));
    }

    // Group units by project_id
    let mut units_by_project: BTreeMap<String, Vec<&CodeUnit>> = BTreeMap::new();
    for u in &facts.units {
        units_by_project
            .entry(u.project_id.clone())
            .or_default()
            .push(u);
    }

    let mut project_order: Vec<(String, String)> = projects
        .iter()
        .map(|p| {
            let name = if p.name.is_empty() {
                p.id.clone()
            } else {
                p.name.clone()
            };
            (p.id.clone(), name)
        })
        .collect();

    for pid in units_by_project.keys() {
        if !project_order.iter().any(|(id, _)| id == pid) {
            project_order.push((pid.clone(), pid.clone()));
        }
    }

    let mut branches = Vec::new();
    for (project_id, project_name) in project_order {
        let Some(project_units) = units_by_project.get(&project_id) else {
            branches.push(TreeProjectBranch {
                project_id,
                project_name,
                categories: Vec::new(),
            });
            continue;
        };

        let mut by_cat: HashMap<&'static str, Vec<TreeUnitNode>> = HashMap::new();

        for u in project_units {
            let is_iface = u.is_java_interface();
            // Implementation-class-first: skip interfaces that already have local implementations.
            if is_iface && iface_impls.contains_key(u.id.as_str()) {
                continue;
            }

            let category = u.tree_category();
            let unimplemented = is_iface && !matches!(category, "foundation" | "data");

            // Build interface refs & impl-method -> interface-method lookup for implementation classes
            let mut interfaces = Vec::new();
            let mut method_to_iface: HashMap<&str, (String, String)> = HashMap::new();

            if !is_iface {
                for binding in &u.signals.service_contracts {
                    if binding.interface_id.is_empty() {
                        continue;
                    }
                    let iface_unit = unit_by_id.get(binding.interface_id.as_str()).copied();
                    let iface_name = binding
                        .interface_name
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .or_else(|| iface_unit.map(|iu| iu.display_name()))
                        .unwrap_or(&binding.interface_id)
                        .to_string();

                    let iface_methods: Vec<String> = iface_unit
                        .map(|iu| {
                            iu.methods
                                .iter()
                                .map(|m| m.method_key().to_string())
                                .collect()
                        })
                        .unwrap_or_else(|| {
                            binding
                                .methods
                                .iter()
                                .map(|(_, name)| name.clone())
                                .collect()
                        });

                    for (key, declaration) in &binding.methods {
                        method_to_iface.insert(
                            key.as_str(),
                            (binding.interface_id.clone(), declaration.clone()),
                        );
                    }

                    let implementations = iface_impls
                        .get(binding.interface_id.as_str())
                        .cloned()
                        .unwrap_or_default();

                    interfaces.push(TreeInterfaceRef {
                        interface_id: binding.interface_id.clone(),
                        name: iface_name,
                        methods: iface_methods,
                        implementations,
                    });
                }
            }

            let mut primary_methods = Vec::new();
            let mut helper_methods = Vec::new();
            for m in &u.methods {
                let key = m.method_key();
                let item = TreeMethodItem {
                    id: format!("{}#{}", u.id, key),
                    name: key.to_string(),
                    helper: !is_iface && m.helper,
                    interface_method: method_to_iface.get(key).cloned(),
                };
                if item.helper {
                    helper_methods.push(item);
                } else {
                    primary_methods.push(item);
                }
            }

            by_cat.entry(category).or_default().push(TreeUnitNode {
                unit_id: u.id.clone(),
                label: u.display_name().to_string(),
                file: u.file.clone(),
                category,
                is_interface: is_iface,
                unimplemented,
                interfaces,
                primary_methods,
                helper_methods,
            });
        }

        let mut categories = Vec::new();
        for &cat in CATEGORY_ORDER {
            if let Some(mut units) = by_cat.remove(cat) {
                units.sort_by(|a, b| a.label.cmp(&b.label));
                categories.push(TreeCategoryBranch {
                    category: cat,
                    units,
                });
            }
        }

        branches.push(TreeProjectBranch {
            project_id,
            project_name,
            categories,
        });
    }

    branches
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::types::{ServiceContractBinding, UnitMethod, UnitRole, UnitSignals};

    fn make_unit(
        id: &str,
        symbol: &str,
        layer: &str,
        is_interface: bool,
        contracts: Vec<ServiceContractBinding>,
        methods: Vec<(&str, bool)>,
    ) -> CodeUnit {
        CodeUnit {
            id: id.into(),
            project_id: "backend".into(),
            stack: "java".into(),
            kind: if is_interface { "interface" } else { "service" }.into(),
            symbol: symbol.into(),
            fqn: format!("com.demo.{symbol}"),
            file: format!("src/{symbol}.java"),
            role: UnitRole {
                category: "component".into(),
                layer: Some(layer.into()),
                role_source: None,
            },
            methods: methods
                .into_iter()
                .map(|(name, helper)| UnitMethod {
                    name: name.into(),
                    key: Some(name.into()),
                    helper,
                    params: vec![],
                })
                .collect(),
            signals: UnitSignals {
                interface: is_interface,
                service_contracts: contracts,
            },
        }
    }

    #[test]
    fn groups_by_impl_class_and_keeps_standalone_mapper() {
        let facts = FactsSnapshot {
            units: vec![
                make_unit(
                    "p:PayService",
                    "PayService",
                    "function",
                    true,
                    vec![],
                    vec![("pay", false)],
                ),
                make_unit(
                    "p:AliPayService",
                    "AliPayService",
                    "function",
                    false,
                    vec![ServiceContractBinding {
                        interface_id: "p:PayService".into(),
                        interface_name: Some("PayService".into()),
                        methods: BTreeMap::from([("pay".into(), "pay".into())]),
                    }],
                    vec![("pay", false), ("sign", true)],
                ),
                make_unit(
                    "p:WechatPayService",
                    "WechatPayService",
                    "function",
                    false,
                    vec![ServiceContractBinding {
                        interface_id: "p:PayService".into(),
                        interface_name: Some("PayService".into()),
                        methods: BTreeMap::new(),
                    }],
                    vec![("pay", false)],
                ),
                make_unit(
                    "p:OrderMapper",
                    "OrderMapper",
                    "foundation",
                    true,
                    vec![],
                    vec![("selectList", false)],
                ),
            ],
            entries: vec![],
            links: vec![],
            ..Default::default()
        };

        let tree = build_project_tree(&[], &facts);
        assert_eq!(tree.len(), 1);
        let core = tree[0]
            .categories
            .iter()
            .find(|c| c.category == "function")
            .expect("core category");
        // PayService is NOT duplicated as top-level parent; only AliPayService and WechatPayService appear.
        assert_eq!(core.units.len(), 2);
        let ali = &core.units[0];
        assert_eq!(ali.label, "AliPayService");
        assert_eq!(ali.interfaces.len(), 1);
        assert_eq!(ali.interfaces[0].implementations.len(), 2);
        assert_eq!(ali.primary_methods.len(), 1);
        assert_eq!(ali.helper_methods.len(), 1);

        let foundation = tree[0]
            .categories
            .iter()
            .find(|c| c.category == "foundation")
            .expect("foundation category");
        assert_eq!(foundation.units.len(), 1);
        assert_eq!(foundation.units[0].label, "OrderMapper");
        assert!(foundation.units[0].is_interface);
        assert!(!foundation.units[0].unimplemented);
    }
}
