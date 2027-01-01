//! Exercise the same streaming accumulator as raster AICc and D/I.
#[path = "../src/project/enmeval/maps/mass.rs"]
mod mass;
use mass::Mass;

#[test]
fn streamed_log_mass_retains_very_large_and_negative_offsets() {
    for offset in [-10000., 0., 10000.] {
        let mut m = Mass::default();
        for x in [0.0_f64, 0.1, 0.2, 0.7] {
            m.add(offset + x.ln()).unwrap();
        }
        assert_eq!(m.cells, 4);
        assert!((m.log_total().unwrap() - offset).abs() < 1e-10);
        assert!((m.probability(offset + 0.7f64.ln()) - 0.7).abs() < 1e-11);
    }
}
#[test]
fn zero_domain_and_missing_logs_are_distinct() {
    let mut m = Mass::default();
    assert_eq!(m.cells, 0);
    assert!(m.log_total().is_none());
    m.add(f64::NEG_INFINITY).unwrap();
    assert_eq!(m.cells, 1);
    assert!(m.log_total().is_none());
    assert!(m.add(f64::NAN).is_err());
    assert!(m.add(f64::INFINITY).is_err());
}

use sdmflow_engine::enm_stats::Mess;
#[path = "../src/project/enmeval/maps/variables.rs"]
mod variables;
use variables::Continuous;

#[test]
fn mess_is_invariant_to_codes_assigned_to_factor_levels() {
    let names = ["a".to_string(), "factor".to_string(), "z".to_string()];
    let reference = [vec![0., 8., 50.], vec![4., 8., 100.], vec![1., 8., 75.]];
    let m = Continuous::new(&names, &["factor".into()], &reference).unwrap();
    assert_eq!(m.names, ["a", "z"]);
    assert_eq!(m.score(&[-1., 8., 70.]).unwrap(), -25.);
    assert_eq!(m.score(&[-1., -9000., 70.]).unwrap(), -25.);
    assert!(m.score(&[0., 1.]).is_err());
    assert!(Continuous::new(&names, &names, &reference).is_err());
}
