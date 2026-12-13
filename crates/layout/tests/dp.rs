use layout::dp::*;
#[test]
fn pitch_and_arrow_centres() {
    for (n, want) in [
        (4, 36.),
        (7, 36.),
        (20, 21.),
        (40, 14.),
        (100, 14.),
        (5000, 14.),
    ] {
        assert_eq!(grid_pitch(n, 1, 432.), want);
        assert_eq!(grid_pitch(1, n, 432.), want);
    }
    assert_eq!(
        arrow_path((0, 0), (0, 2), 36.),
        [(18., 18.), (54., 0.), (90., 18.)]
    );
    assert_eq!(
        arrow_path((0, 0), (0, 2), 14.),
        [(7., 7.), (21., 0.), (35., 7.)]
    );
}
