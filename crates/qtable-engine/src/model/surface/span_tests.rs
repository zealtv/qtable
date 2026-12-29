use super::*;

#[test]
fn the_less_firm_end_stops_and_two_as_firm_trade_places() {
    for (firm, settled) in [
        ([0, 1], [0.25, 0.25]),
        ([1, 0], [0.75, 0.75]),
        ([1, 1], [0.25, 0.75]),
    ] {
        let mut ends = [0.75, 0.25];
        assert!(JointKind::Span.order(&mut ends, |end| firm[end]));
        assert_eq!(ends, settled);
        assert!(!JointKind::Span.order(&mut ends, |_| unreachable!("in order")));
    }
    let mut place = [0.75, 0.25];
    assert!(!JointKind::Xy.order(&mut place, |_| 0), "a pad's may cross");
}

#[test]
fn a_window_slides_with_its_width_and_stops_at_the_range() {
    let window = |ends| Window {
        ends,
        range: [-10.0, 10.0],
    };
    let shown = window([-5.0, 0.0]);
    assert_eq!(shown.place(), 5.0 / 15.0);
    for (place, ends) in [(0.0, [-10.0, -5.0]), (1.0, [5.0, 10.0]), (2.0, [5.0, 10.0])] {
        assert_eq!(shown.at(place), ends);
        assert_eq!(window(ends).place(), f64::min(place, 1.0));
    }
    assert_eq!(shown.from_low(-20.0), [-10.0, -5.0]);
    assert_eq!(shown.from_low(2.5), [2.5, 7.5]);
    assert_eq!(shown.from_low(9.0), [5.0, 10.0]);
    // One that fills the range has nowhere to go.
    let full = window([-10.0, 10.0]);
    assert_eq!((full.place(), full.at(0.7)), (0.0, [-10.0, 10.0]));
}
