use codial_domain::analysis::{CodeUnit, Method};
pub(crate) fn redis_factory(
    u: &CodeUnit,
    m: &Method,
    qualified: fn(&CodeUnit, &str) -> Option<String>,
) -> bool {
    let Some(ty) = &m.returns else { return false };
    let path = if let Some((module, ty)) = ty.split_once('.') {
        qualified(u, module).map(|q| format!("{q}.{ty}"))
    } else {
        qualified(u, ty)
    };
    matches!(
        path.as_deref(),
        Some(
            "redis.Redis"
                | "redis.asyncio.Redis"
                | "redis.asyncio.client.Redis"
                | "redis.client.Redis"
        )
    )
}
