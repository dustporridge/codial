use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES
            .binary_search_by_key(&path, |(key, _)| *key)
            .ok()
            .map(|i| Cow::Borrowed(FILES[i].1)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(FILES
            .iter()
            .filter(|(key, _)| key.starts_with(path))
            .map(|(key, _)| (*key).into())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::sync::Arc;

    #[test]
    fn embedded_icons_render_at_desktop_sizes() {
        let renderer = SvgRenderer::new(Arc::new(Assets));
        let files = Assets.list("lucide/").unwrap();
        assert!(!files.is_empty());
        assert!(Assets.load("missing.svg").unwrap().is_none());
        for path in files {
            let data = Assets.load(&path).unwrap().unwrap();
            let svg = renderer.parse_svg(&data).unwrap();
            for pixels in [12, 14, 16, 18, 24, 32] {
                let side = DevicePixels(pixels);
                let image = renderer
                    .render_parsed(&svg, SvgSize::ExactSize(size(side, side)))
                    .unwrap();
                let frame = image.as_bytes(0).unwrap();
                assert!(
                    frame.chunks_exact(4).any(|p| p[3] > 0),
                    "{path} at {pixels}px"
                );
            }
        }
    }
}
