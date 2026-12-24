use crate::{
    analysis::syntax::nodes,
    model::{CodeUnit, LineSpan},
};
use anyhow::{Context, Result};
use std::collections::HashMap;
use tree_sitter::Parser;
#[derive(Default)]
pub struct Parsers {
    pool: HashMap<&'static str, Parser>,
}
impl Parsers {
    pub fn parse(
        &mut self,
        src: &str,
        unit: &mut CodeUnit,
        siblings: &mut Vec<CodeUnit>,
        driver: &dyn crate::analysis::core::traits::LanguageDriver,
        frameworks: &crate::analysis::core::traits::ActiveFrameworks,
    ) -> Result<Option<String>> {
        let ext = unit.file.rsplit('.').next().unwrap_or_default();
        let transformed = crate::analysis::registry::FRAMEWORKS
            .iter()
            .filter(|p| p.template() == Some(&unit.stack))
            .find_map(|p| p.prepare(&unit.file, src));
        let source = transformed.as_deref().unwrap_or(src);
        let (name, grammar) = driver.grammar(ext);
        let parser = match self.pool.entry(name) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let mut parser = Parser::new();
                parser.set_language(&grammar)?;
                e.insert(parser)
            }
        };
        let tree = parser.parse(source, None).context("语法树解析中止")?;
        let root = tree.root_node();
        let warning = root.has_error().then(|| {
            let issue = nodes(root)
                .find(|n| n.is_error() || n.is_missing())
                .unwrap_or(root);
            format!(
                "第 {} 行语法树包含解析错误，部分声明可能不完整",
                issue.start_position().row + 1
            )
        });
        unit.span = Some(LineSpan {
            start_line: root.start_position().row + 1,
            end_line: root.end_position().row + 1,
        });
        driver.extract(root, source, unit, siblings, frameworks);
        for framework in frameworks {
            framework.enrich(root, source, src, unit, parser);
        }
        for u in siblings.iter_mut().chain(std::iter::once(unit)) {
            u.referenced_symbols.sort();
            u.referenced_symbols.dedup();
            crate::analysis::responsibility::order(u);
        }
        Ok(warning)
    }
}
