use super::*;
#[test]
fn siblings_share_the_scorer_threshold_but_keep_separate_votes() {
    let form = Frozen {
        template_id: "a".into(),
        title: "T".into(),
        description: None,
        allow_comment: true,
        questions: ["a", "b"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| Question {
                id: id.into(),
                order: i as u32,
                label: id.into(),
                description: None,
            })
            .collect(),
    };
    let counts = Count {
        eligible_slot_count: 15,
        completed_slot_count: 11,
        comment_count: 0,
    };
    let mut votes = (0..11)
        .map(|i| {
            (
                SubjectId::new(&format!("u{}", i % 9)).unwrap(),
                Answers::from([
                    ("a".into(), Answer::Score(4)),
                    ("b".into(), Answer::Score(3)),
                ]),
            )
        })
        .collect::<Vec<_>>();
    let result = aggregate(&form, &votes, &counts, None);
    assert!(
        result
            .questions
            .iter()
            .all(|q| q.suppressed && q.n_scored == 0 && q.distribution.values().all(|n| *n == 0))
    );
    votes[10].0 = SubjectId::new("another").unwrap();
    votes[10]
        .1
        .insert("b".into(), Answer::Other("cannot_assess".into()));
    let result = aggregate(&form, &votes, &counts, None);
    assert!(result.overall_suppressed && result.questions[1].suppressed);
    assert_eq!(result.questions[1].n_cannot_assess, 0);
    assert_eq!(result.questions[0].distribution[&4], 11);
    assert_eq!(result.questions[0].n_scored, 11);
    assert!(!result.questions[0].suppressed);
}
