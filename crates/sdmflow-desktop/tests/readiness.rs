use sdmflow_desktop::project::{prepare, restore, Preparation, Progress, Project};
use std::fs;

#[test]
fn metric_dictionary_uses_the_research_term_for_true_skill_statistic() {
    let metrics = sdmflow_engine::analysis::metrics("binary").unwrap();
    let tss = metrics.iter().find(|item| item.key == "TSS").unwrap();
    assert_eq!(tss.title, "真实技能统计量");
}

#[test]
fn reopening_preserves_why_a_completed_check_is_not_trainable() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(Preparation::load(tmp.path()).unwrap().is_none());
    let input = tmp.path().join("data.csv");
    let p = Project {
        observations: input.clone(),
        table_columns: vec!["x".into()],
        response: "binary".into(),
        cv: "user".into(),
        models: vec!["GLM".into()],
        ..Default::default()
    };
    for (name, folds, expected_ready) in [
        ("invalid", [1, 1, 2, 2], false),
        ("valid", [1, 2, 1, 2], true),
    ] {
        let mut table = String::from("species,response,fold,x\n");
        for (i, fold) in folds.iter().enumerate() {
            table.push_str(&format!("sp,{},{fold},{i}\n", i / 2));
        }
        fs::write(&input, table).unwrap();
        let dir = tmp.path().join(name);
        let check = prepare(&p, &dir, &Progress::default()).unwrap();
        let reopened = Preparation::load(&dir).unwrap().unwrap();
        assert_eq!(reopened.validation_ready, expected_ready);
        assert_eq!(reopened.issues, check.issues);
        assert_eq!(reopened.issues.is_empty(), expected_ready);
        assert_eq!(
            (reopened.jobs, reopened.records, reopened.presences),
            (1, 4, 2)
        );
        if !expected_ready {
            assert!(reopened.issues[0].contains("PA1_RUN1"));
            assert!(reopened.issues[0].contains("第 1 折"));
        }
        let summary = restore(&dir).unwrap().unwrap();
        assert_eq!((summary.presences, summary.background), (2, 2));
        fs::write(dir.join("calibration.csv"), "tampered").unwrap();
        assert!(Preparation::load(&dir).is_err());
    }
}
