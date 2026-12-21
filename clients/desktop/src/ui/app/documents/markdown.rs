//! Markdown section selection and bounded review of the changed lines.
pub(in crate::ui::app) fn sections(body: &str) -> Vec<(&str, &str)> {
    let mut headings = Vec::new();
    let mut offset = 0;
    let mut fence = None;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if fence == Some(marker) {
                fence = None
            } else if fence.is_none() {
                fence = Some(marker)
            }
        } else if fence.is_none() && trimmed.starts_with("## ") {
            headings.push((offset, trimmed.trim()))
        }
        offset += line.len()
    }
    headings
        .iter()
        .enumerate()
        .map(|(i, (start, title))| {
            (
                *title,
                &body[*start..headings.get(i + 1).map_or(body.len(), |x| x.0)],
            )
        })
        .collect()
}

pub(in crate::ui::app) fn changes<'a>(before: &'a str, after: &'a str) -> (&'a str, &'a str) {
    let prefix = before
        .split_inclusive('\n')
        .zip(after.split_inclusive('\n'))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    let (a, b) = (&before[prefix..], &after[prefix..]);
    let suffix = a
        .split_inclusive('\n')
        .rev()
        .zip(b.split_inclusive('\n').rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    (&a[..a.len() - suffix], &b[..b.len() - suffix])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sections_ignore_examples() {
        let doc = "## 需求\n```md\n## 示例\n```\n## 验证\n内容";
        let sections = sections(doc);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[1].1, "## 验证\n内容");
        assert_eq!(
            changes("首行\n旧\n末尾", "首行\n新\n末尾"),
            ("旧\n", "新\n")
        );
    }
}
