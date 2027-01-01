use sdmflow_engine::enm_partition::NullSampler;
#[test]
fn sequential_r_draws_use_one_stream_and_never_cross_spatial_boundaries() {
    let mut s = NullSampler::new(42);
    let expected = [
        [1, 5, 10, 19, 14, 12],
        [10, 1, 8, 18, 17, 14],
        [9, 5, 6, 14, 12, 17],
    ];
    for row in expected {
        let mut a = s.select(&(1..=10).collect::<Vec<_>>(), 3).unwrap();
        a.extend(s.select(&(11..=20).collect::<Vec<_>>(), 3).unwrap());
        assert_eq!(a, row);
    }
    assert!(s.select(&[1, 2], 3).is_err());
}
#[test]
fn unpartitioned_draw_matches_base_r() {
    let mut s = NullSampler::new(211);
    for row in [[3, 15, 4, 10, 13, 14, 5], [11, 20, 4, 7, 18, 14, 5]] {
        assert_eq!(s.select(&(1..=20).collect::<Vec<_>>(), 7).unwrap(), row);
    }
}

#[test]
fn random_background_and_next_fold_draw_replay_the_terra_1_8_93_fixture() {
    use sdmflow_engine::background::BackgroundRng;
    use sdmflow_engine::enm_partition::after_background;
    let mut rng = BackgroundRng::new(42).unwrap();
    let bg = rng
        .terra_memory((0..320).collect(), 20, 26., 1., 90)
        .unwrap();
    assert_eq!(bg.len(), 90);
    assert_eq!(
        bg[..16].iter().map(|i| i + 1).collect::<Vec<_>>(),
        [39, 32, 222, 57, 118, 157, 87, 271, 112, 97, 177, 92, 33, 257, 176, 14]
    );
    let groups = after_background(&mut rng, 84, 4).unwrap();
    assert_eq!(
        groups[..19],
        [1, 4, 2, 2, 3, 2, 4, 4, 3, 2, 4, 3, 3, 1, 1, 2, 4, 3, 4]
    );
}
