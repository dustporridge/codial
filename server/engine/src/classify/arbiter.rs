use super::rule::*;
use codial_domain::analysis::*;
pub(crate) fn decide<'a>(
    c: &Context,
    rules: impl Iterator<Item = &'a dyn ClassifyRule>,
) -> (Role, ClassificationTrace) {
    let votes: Vec<_> = rules
        .filter_map(|r| {
            r.evaluate(c)
                .map(|v| ((v.strength, r.priority()), r.id(), v))
        })
        .collect();
    arbitrate(&c.unit().id, votes)
}
type Candidate = ((u8, Priority), &'static str, RuleVote);
fn arbitrate(unit: &str, mut votes: Vec<Candidate>) -> (Role, ClassificationTrace) {
    votes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut role = Role::Unclassified;
    let mut conflict = false;
    if let Some((best, _, v)) = votes.first() {
        conflict = votes
            .iter()
            .any(|(rank, _, other)| rank == best && v.role != other.role);
        if !conflict {
            role = v.role
        }
    }
    let best_rank = votes.first().map(|v| v.0);
    let matches = votes
        .into_iter()
        .map(|((strength, priority), id, v)| {
            let evidence = match v.method {
                Some(m) => RuleEvidence {
                    kind: "method".into(),
                    id: format!("{unit}#{m}"),
                },
                None => RuleEvidence {
                    kind: "unit".into(),
                    id: unit.into(),
                },
            };
            RuleMatch {
                rule_id: id.into(),
                version: 1,
                origin: match priority {
                    Priority::Common => "common",
                    Priority::Language => "language",
                    Priority::Framework => "framework",
                }
                .into(),
                role: v.role,
                strength,
                selected: !conflict && role == v.role && Some((strength, priority)) == best_rank,
                evidence: vec![evidence],
            }
        })
        .collect();
    (role, ClassificationTrace { matches, conflict })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn candidate(id: &'static str, rank: u8, p: Priority, role: Role) -> Candidate {
        (
            (rank, p),
            id,
            RuleVote {
                role,
                strength: rank,
                method: None,
            },
        )
    }
    #[test]
    fn conflicting_top_votes_require_review_in_any_order() {
        let a = || candidate("a", 90, Priority::Framework, CORE);
        let b = || candidate("b", 90, Priority::Framework, ENTRY);
        let (role, trace) = arbitrate("u", vec![a(), b()]);
        assert_eq!(role, Role::Unclassified);
        assert!(trace.conflict && trace.matches.iter().all(|m| !m.selected));
        assert_eq!(
            serde_json::to_value(trace).unwrap(),
            serde_json::to_value(arbitrate("u", vec![b(), a()]).1).unwrap()
        );
    }
    #[test]
    fn stronger_evidence_precedes_origin_and_only_best_is_selected() {
        let (role, t) = arbitrate(
            "u",
            vec![
                candidate("a", 50, Priority::Framework, ENTRY),
                candidate("b", 80, Priority::Language, CORE),
                candidate("c", 70, Priority::Language, CORE),
                candidate("d", 80, Priority::Common, EXIT),
            ],
        );
        assert_eq!(role, CORE);
        assert_eq!(t.matches.iter().filter(|m| m.selected).count(), 1);
        assert_eq!(t.matches[0].rule_id, "b");
    }
}
