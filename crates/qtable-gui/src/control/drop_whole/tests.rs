use super::*;
use iced::advanced::widget::operation;
use iced::widget::{Space, text_input};

#[test]
fn groups_leave_in_order_until_the_rest_fits_and_unlisted_ones_stay() {
    let sizes = |kept: &[char]| -> f32 {
        kept.iter()
            .map(|c| match c {
                'a' => 10.0,
                'b' => 20.0,
                'c' => 30.0,
                _ => 40.0,
            })
            .sum()
    };
    let wanted = ['a', 'b', 'c', 'd'];
    let order = ['c', 'a', 'b'];
    assert_eq!(keep(&wanted, &order, |k| sizes(k) <= 100.0), wanted);
    assert_eq!(keep(&wanted, &order, |k| sizes(k) <= 99.0), ['a', 'b', 'd']);
    assert_eq!(keep(&wanted, &order, |k| sizes(k) <= 69.0), ['b', 'd']);
    assert_eq!(keep(&wanted, &order, |k| sizes(k) <= 59.0), ['d']);
    assert_eq!(
        keep(&wanted, &order, |_| false),
        ['d'],
        "d is not in the order"
    );
}

/// A bar of fixed blocks; each block's x, or None when hidden.
fn placed(bar: Bar<'_, ()>, room: f32) -> Vec<Option<f32>> {
    let renderer = crate::grid::test_renderer();
    let mut element: Element<'_, ()> = bar.into();
    let mut tree = Tree::new(&element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(room, 40.0)),
    );
    assert_eq!(node.size().width, room, "a bar fills its row");
    let shown = shown(&tree).to_vec();
    Layout::new(&node)
        .children()
        .zip(shown)
        .map(|(child, shown)| shown.then_some(child.bounds().x))
        .collect()
}

fn block(width: f32) -> Space {
    Space::new().width(width).height(20)
}

fn sample<'a>() -> Bar<'a, ()> {
    bar(10.0)
        .push(block(50.0))
        .leaving(3, block(40.0))
        .leaving(1, block(30.0))
        .leaving(2, block(20.0))
        .leaving(1, block(30.0))
        .push(block(50.0))
}

#[test]
fn a_bar_with_room_shows_every_item_at_its_natural_width() {
    // 50 + 40 + 30 + 20 + 30 + 50 and five gaps of 10.
    assert_eq!(
        placed(sample(), 270.0),
        [
            Some(0.0),
            Some(60.0),
            Some(110.0),
            Some(150.0),
            Some(180.0),
            Some(220.0)
        ]
    );
}

#[test]
fn a_narrow_bar_drops_the_lowest_rank_whole_and_its_members_together() {
    // One point short: both rank-1 items leave together, and the rest close up.
    assert_eq!(
        placed(sample(), 269.0),
        [Some(0.0), Some(60.0), None, Some(110.0), None, Some(140.0)]
    );
    // Then rank 2, then rank 3; the items that never leave stay even past the room.
    assert_eq!(
        placed(sample(), 189.0),
        [Some(0.0), Some(60.0), None, None, None, Some(110.0)]
    );
    assert_eq!(
        placed(sample(), 159.0),
        [Some(0.0), None, None, None, None, Some(60.0)]
    );
    assert_eq!(
        placed(sample(), 20.0),
        [Some(0.0), None, None, None, None, Some(60.0)]
    );
}

#[test]
fn a_filler_takes_what_is_left_and_counts_its_least_while_the_others_fit() {
    let bar = || {
        bar::<()>(10.0)
            .push(block(50.0))
            .fill(40.0, Space::new().width(Length::Fill).height(20))
            .leaving(1, block(30.0))
            .push(block(20.0))
    };
    // 50 + 40 + 30 + 20 and three gaps: everything at 170; the filler grows past it.
    assert_eq!(
        placed(bar(), 300.0),
        [Some(0.0), Some(60.0), Some(240.0), Some(280.0)]
    );
    assert_eq!(
        placed(bar(), 170.0),
        [Some(0.0), Some(60.0), Some(110.0), Some(150.0)]
    );
    // Short of the filler's least, the leaving item goes and the filler takes its room.
    assert_eq!(
        placed(bar(), 169.0),
        [Some(0.0), Some(60.0), None, Some(149.0)]
    );
}

#[test]
fn a_gap_replaces_the_spacing_before_its_item() {
    let bar = bar::<()>(10.0)
        .push(block(50.0))
        .push(block(20.0))
        .gap(2.0)
        .push(block(20.0));
    assert_eq!(placed(bar, 200.0), [Some(0.0), Some(52.0), Some(82.0)]);
}

#[test]
fn a_hidden_item_takes_no_focus() {
    struct Count(usize);
    impl Operation for Count {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn focusable(
            &mut self,
            _: Option<&iced::widget::Id>,
            _: Rectangle,
            _: &mut dyn operation::Focusable,
        ) {
            self.0 += 1;
        }
    }
    let count = |room: f32| {
        let renderer = crate::grid::test_renderer();
        let mut element: Element<'_, ()> = bar(0.0)
            .push(block(50.0))
            .leaving(
                1,
                iced::widget::container(text_input("", "typed").on_input(|_| ())).width(80),
            )
            .into();
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(room, 40.0)),
        );
        let mut count = Count(0);
        element
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut count);
        count.0
    };
    assert_eq!(count(200.0), 1);
    assert_eq!(count(100.0), 0);
}

/// Items that yield keep their widths until every group has left, then share what is missing, and
/// what follows them stays inside the room.
#[test]
fn items_that_yield_narrow_together_only_once_every_group_has_left() {
    let bar = || {
        bar::<()>(10.0)
            .yielding(block(60.0))
            .yielding(block(40.0))
            .push(block(30.0))
            .leaving(1, block(50.0))
            .fill(0.0, Space::new().width(Length::Fill).height(20))
    };
    let xs = |room: f32| -> Vec<f32> { placed(bar(), room).into_iter().flatten().collect() };
    assert_eq!(xs(220.0)[..4], [0.0, 70.0, 120.0, 160.0], "all of it");
    assert_eq!(xs(150.0)[..3], [0.0, 70.0, 120.0], "the group has left");
    // Half of the 100 they have between them is missing.
    assert_eq!(xs(100.0)[..3], [0.0, 40.0, 70.0]);
}
