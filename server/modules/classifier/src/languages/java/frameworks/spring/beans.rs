use crate::model::CodeUnit;

fn decapitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
    }
}

pub(in crate::languages::java) fn bean_name_matches(u: &CodeUnit, qualifier: &str) -> bool {
    u.signals.bean_name.as_deref() == Some(qualifier)
        || u.symbol == qualifier
        || decapitalize(&u.symbol) == qualifier
}

pub(in crate::languages::java) fn primary(unit: &CodeUnit) -> bool {
    unit.signals.annotations.iter().any(|a| a == "Primary")
}
