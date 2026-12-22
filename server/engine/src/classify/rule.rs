use crate::facts::FactSnapshot;
use codial_domain::analysis::*;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Priority {
    Common,
    Language,
    Framework,
}
pub(crate) struct Context<'a> {
    pub facts: &'a FactSnapshot<'a>,
    pub index: usize,
    pub enhanced: bool,
}
impl Context<'_> {
    pub fn unit(&self) -> &CodeUnit {
        &self.facts.units[self.index]
    }
    pub fn has(&self, f: &str) -> bool {
        self.facts.observations[self.index].flags.contains(&f)
    }
}
pub(crate) trait ClassifyRule: Sync {
    fn id(&self) -> &'static str;
    fn priority(&self) -> Priority;
    fn evaluate(&self, c: &Context) -> Option<RuleVote>;
}
pub(crate) struct RuleVote {
    pub role: Role,
    pub strength: u8,
    pub method: Option<String>,
}
pub(crate) struct Rule(
    pub &'static str,
    pub Priority,
    pub u8,
    pub Role,
    pub fn(&Context) -> bool,
);
impl ClassifyRule for Rule {
    fn id(&self) -> &'static str {
        self.0
    }
    fn priority(&self) -> Priority {
        self.1
    }
    fn evaluate(&self, c: &Context) -> Option<RuleVote> {
        (self.4)(c).then(|| RuleVote {
            role: self.3,
            strength: self.2,
            method: if self.3 == CORE {
                c.facts.observations[c.index].method.clone()
            } else {
                None
            },
        })
    }
}
pub(crate) const CORE: Role = Role::Component {
    layer: Layer::Function,
};
pub(crate) const ENTRY: Role = Role::Component {
    layer: Layer::Entry,
};
pub(crate) const EXIT: Role = Role::Component {
    layer: Layer::Foundation,
};
