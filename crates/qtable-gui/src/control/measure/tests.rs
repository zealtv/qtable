use super::*;

const FACE_SIZE: f32 = 11.0;

fn face() -> Face {
    Face::canvas(FACE_SIZE)
}

#[test]
fn a_label_that_fits_is_returned_whole() {
    let whole = width("Opacity", face());
    assert_eq!(fit("Opacity", whole, face()), "Opacity");
    assert_eq!(fit_ellipsis("Opacity", whole, face()), "Opacity");
}

#[test]
fn fit_keeps_the_longest_prefix_that_measures_within_the_room() {
    let room = width("Opaci", face());
    assert_eq!(fit("Opacity", room, face()), "Opaci");
    assert!(width(&fit("Opacity", room - 0.5, face()), face()) <= room - 0.5);
}

#[test]
fn fit_ellipsis_includes_the_ellipsis_in_the_room() {
    let room = width("Opaci…", face());
    let shown = fit_ellipsis("Opacity", room, face());
    assert_eq!(shown, "Opaci…");
    assert!(width(&shown, face()) <= room);
}

#[test]
fn a_very_narrow_room_still_shows_the_first_character() {
    assert_eq!(fit("Opacity", 0.0, face()), "O");
    assert_eq!(fit_ellipsis("Opacity", 0.0, face()), "O…");
}

#[test]
fn clipping_follows_width_not_character_count() {
    let narrow = "i".repeat(30);
    let wide = "W".repeat(30);
    let room = width(&"W".repeat(10), face());
    assert_eq!(
        fit(&narrow, room, face()),
        narrow,
        "thirty narrow letters fit"
    );
    assert!(fit(&wide, room, face()).chars().count() <= 10);
}

#[test]
fn multibyte_text_is_cut_on_a_character_boundary() {
    let label = "ééééééééé";
    let room = width("éééé", face());
    assert_eq!(fit(label, room, face()), "éééé");
}

#[test]
fn the_value_font_measures_wider_than_nothing() {
    let face = Face::value(Pixels(FACE_SIZE));
    assert!(width("/bop/drums", face) > width("/", face));
    assert_eq!(width("", face), 0.0);
}

/// Fits by character count, so the address tests read without a font.
fn chars_within(n: usize) -> impl Fn(&str) -> bool {
    move |s: &str| s.chars().count() <= n
}

#[test]
fn an_address_that_fits_is_kept_whole() {
    assert_eq!(middle_address("/fader/1", chars_within(8)), "/fader/1");
}

#[test]
fn an_address_is_cut_in_the_middle_keeping_its_first_and_last_segments() {
    let address = "/synth/voice/3/filter/cutoff";
    assert_eq!(
        middle_address(address, chars_within(22)),
        "/synth/…/filter/cutoff"
    );
    assert_eq!(middle_address(address, chars_within(16)), "/synth/…/cutoff");
}

#[test]
fn a_tight_room_keeps_only_the_last_segment_then_its_end() {
    let address = "/synth/voice/3/filter/cutoff";
    assert_eq!(middle_address(address, chars_within(9)), "…/cutoff");
    assert_eq!(middle_address(address, chars_within(4)), "…off");
    assert_eq!(
        middle_address("/averyveryverylongname", chars_within(6)),
        "…gname"
    );
}

#[test]
fn fit_address_measures_within_the_room() {
    let address = "/synth/voice/3/filter/cutoff";
    let room = width("/synth/…/cutoff", face());
    let shown = fit_address(address, room, face());
    assert_eq!(shown, "/synth/…/cutoff");
    assert!(width(&shown, face()) <= room);
}

#[test]
fn a_message_that_fits_is_kept_whole() {
    let fits = chars_within(12);
    assert_eq!(
        middle_message("/fader/1", "0.5", fits),
        ("/fader/1".into(), "0.5".into())
    );
}

#[test]
fn a_message_loses_its_arguments_then_the_middle_of_its_address() {
    // As the lane-name column narrows (design of 2026-12-16): the arguments go first, then the
    // middle segments, keeping the first and the last, so lanes that differ at the end differ.
    let (address, arguments) = ("/{shuffle(0..49)}/cue/hp/freq", "{rand(200, 4000)}");
    let shown = |n| {
        let (a, b) = middle_message(address, arguments, chars_within(n));
        if b.is_empty() { a } else { format!("{a} {b}") }
    };
    assert_eq!(shown(47), "/{shuffle(0..49)}/cue/hp/freq {rand(200, 4000)}");
    assert_eq!(shown(46), "/{shuffle(0..49)}/cue/hp/freq …");
    assert_eq!(shown(31), "/{shuffle(0..49)}/cue/hp/freq …");
    assert_eq!(shown(30), "/{shuffle(0..49)}/…/hp/freq …");
    assert_eq!(shown(28), "/{shuffle(0..49)}/…/freq …");
    assert_eq!(shown(26), "/{shuffle(0..49)}/…/freq …");
    assert_eq!(shown(25), "…/freq {rand(200, 4000)}");
    assert_eq!(shown(23), "…/freq …");
    assert_eq!(shown(8), "…/freq …");
    assert_eq!(shown(7), "…/freq");
    assert_eq!(shown(4), "…req");
}

#[test]
fn a_slash_inside_an_expression_divides_no_segment() {
    assert_eq!(
        middle_message("/a/{n/2}/b/c", "", chars_within(11)),
        ("/a/…/b/c".into(), String::new())
    );
}

#[test]
fn fit_message_measures_within_the_room() {
    let (address, arguments) = ("/{shuffle(0..49)}/cue/hp/freq", "{rand(200, 4000)}");
    let whole = width(&format!("{address} {arguments}"), face());
    let room = whole - 1.0;
    let (shown, rest) = fit_message(address, arguments, room, face());
    assert_eq!((shown.as_str(), rest.as_str()), (address, "…"));
    assert!(width(&format!("{shown} {rest}"), face()) <= room);
}
