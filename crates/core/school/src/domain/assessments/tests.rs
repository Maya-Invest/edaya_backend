use super::*;
#[test]
fn ties_skip_the_next_rank() {
    let rows = competition(vec![
        ("a".into(), 12.0),
        ("b".into(), 15.0),
        ("c".into(), 15.0),
    ]);
    assert_eq!(rows["b"], (1, 3));
    assert_eq!(rows["c"], (1, 3));
    assert_eq!(rows["a"], (3, 3));
}
#[test]
fn rounding_handles_decimal_boundaries() {
    assert_eq!(round(1.005, None), 1.01);
    assert_eq!(round(1.00499, None), 1.0);
}
