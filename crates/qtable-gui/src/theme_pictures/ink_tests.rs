//! Every text is given its ink. One given none takes a colour iced works out from the theme, which matches
//! no other label.
use super::{Picture, WORKERS, scenes};
use iced::Color;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Where a scene changes with the ink of text given none, in points.
fn left_to_iced(scene: fn() -> super::Window) -> Vec<(usize, usize)> {
    let mut window = scene();
    let mut draw = |ink| {
        window.default_ink = Some(ink);
        // One pixel to the point: a drawing is slow in a test build.
        Picture::at(&mut window, 1.0)
    };
    let (light, dark) = (draw(Color::WHITE), draw(Color::BLACK));
    let row = light.width as usize * 4;
    let rows = light.pixels.chunks(row).zip(dark.pixels.chunks(row));
    let mut places = vec![];
    for (y, (a, b)) in rows.enumerate().filter(|(_, (a, b))| a != b) {
        let pixels = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
        let differing = pixels.enumerate().filter(|(_, (a, b))| a != b);
        // One place for a word, not one for each of its pixels.
        places.extend(differing.map(|(x, _)| (x / 40 * 40, y / 20 * 20)));
    }
    places.sort_unstable();
    places.dedup();
    places
}

#[test]
fn no_text_is_left_to_the_ink_iced_gives_it() {
    let next = AtomicUsize::new(0);
    let draw = || {
        let mut found = vec![];
        while let Some((name, scene)) = scenes::ALL.get(next.fetch_add(1, Ordering::Relaxed)) {
            let places = left_to_iced(*scene);
            if !places.is_empty() {
                found.push(format!("{name} at {places:?}"));
            }
        }
        found
    };
    let found: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS).map(|_| scope.spawn(draw)).collect();
        (workers.into_iter())
            .flat_map(|worker| worker.join().expect("every scene draws"))
            .collect()
    });
    assert!(
        found.is_empty(),
        "text with no colour of its own:\n{}",
        found.join("\n")
    );
}
