//! What a hand, a note and a tick do to the face, in the whole window.
use super::view::{EDITOR, FACE, FOOT, FOOT_LEFT, does, foot, resends};
use super::*;
use crate::control::measure::{Face, width_kept};
use crate::control_focus::{ControlOwner, View, test_registry::declared};
use crate::device_chain::typing_tests::{self, Window};
use crate::drafts::ControlId;
use crate::style::detail;
use iced::Size;
use iced::keyboard::{Key, key::Named};
use qtable_engine::model::{ControlRef, DeliveryParameter as P, NewDevice};
use qtable_engine::sent::OscType;
use std::time::Instant;

fn window(expanded: bool) -> (Window, DeviceId) {
    let (mut app, id) = typing_tests::device(NewDevice::Delivery);
    let fold = ProjectEdit::SetDeviceExpanded {
        device: id,
        expanded,
    };
    crate::edit_actions::run_edit(&mut app, Command::Edit(fold));
    let _ = crate::update::update(&mut app, Message::CheckFieldFocus);
    (Window::new(app), id)
}

fn stored(window: &Window, id: DeviceId) -> &DeliveryDevice {
    delivery_of(window.app.project(), id).unwrap().1
}

fn field(id: DeviceId, field: DeliveryField) -> ControlId {
    ControlId::field(View::Track, DraftKey::Delivery(id, field))
}

fn parameter(id: DeviceId, parameter: P) -> ControlId {
    field(id, DeliveryField::Parameter(parameter))
}

fn pad(id: DeviceId) -> ControlId {
    let owner = ControlOwner::Device(id);
    ControlId::action(View::Track, "delivery-send-all", owner)
}

fn click(window: &mut Window, control: ControlId) {
    window.rest();
    let at = window.bounds(control).center();
    window.click(at);
}

fn passed(address: &str, value: f32) -> qtable_engine::sent::Passing {
    qtable_engine::sent::Passing {
        address: address.into(),
        args: vec![OscType::Float(value)],
        at: Instant::now(),
        source: qtable_engine::source::Source::Output(qtable_engine::model::TrackId(1)),
    }
}

#[test]
fn opening_it_moves_nothing_on_its_face() {
    let (closed, id) = window(false);
    let (open, same) = window(true);
    assert_eq!(id, same);
    let widths = [&closed, &open].map(|window| {
        let (_, device) = window.app.project().device(id).unwrap();
        width(device)
    });
    assert_eq!(widths, [FACE, EDITOR + FACE]);
    for control in [
        parameter(id, P::ChangesOnly),
        parameter(id, P::Resend),
        pad(id),
    ] {
        let [before, after] = [&closed, &open].map(|window| window.bounds(control));
        assert_eq!(after, before + iced::Vector::new(EDITOR, 0.0));
    }
}

#[test]
fn a_press_flips_each_switch_in_one_undo_step() {
    let (mut window, id) = window(true);
    for (switch, first) in [
        (P::ChangesOnly, 1.0),
        (P::Resend, 0.0),
        (P::PassAgainOn, 1.0),
    ] {
        let is = |window: &Window| stored(window, id).value(switch);
        assert_eq!(is(&window), first);
        click(&mut window, parameter(id, switch));
        assert_eq!(is(&window), 1.0 - first, "{switch:?}");
        click(&mut window, parameter(id, switch));
        assert_eq!(is(&window), first);
        window.undo();
        assert_eq!(is(&window), 1.0 - first);
        window.undo();
        assert_eq!(is(&window), first);
    }
}

#[test]
fn a_typed_number_lands_on_return_and_past_its_range_goes_to_the_end() {
    let (mut window, id) = window(true);
    let key_arguments = field(id, DeliveryField::KeyArguments);
    let again = parameter(id, P::PassAgain);
    for (typed, count, seconds) in [("2", 2, 2.0), ("99", 4, 10.0), ("0", 0, 0.1)] {
        for control in [key_arguments, again] {
            click(&mut window, control);
            window.type_text(typed);
            window.key(Key::Named(Named::Enter));
        }
        let now = stored(&window, id);
        assert_eq!((now.key_arguments, now.pass_again), (count, seconds));
    }
    for (typed, sent, gap) in [("2", 2, 5.0), ("9", 4, 9.0), ("900", 4, 500.0)] {
        for control in [parameter(id, P::Sent), parameter(id, P::Gap)] {
            click(&mut window, control);
            window.type_text(typed);
            window.key(Key::Named(Named::Enter));
        }
        let now = stored(&window, id);
        assert_eq!((now.sent, now.gap_ms), (sent, gap));
    }
    // What is no number stays to be put right, and changes nothing.
    let revision = window.app.project_revision();
    let key = DraftKey::Delivery(id, DeliveryField::KeyArguments);
    for text in ["1.5", "-1", "x"] {
        update(&mut window.app, Action::Draft(key, text.into()));
        update(&mut window.app, Action::Submit(key));
        assert!(window.app.drafts.errors.contains_key(&key), "{text}");
    }
    assert_eq!(window.app.project_revision(), revision);
    // Emptied, it goes back.
    update(&mut window.app, Action::Draft(key, String::new()));
    update(&mut window.app, Action::Submit(key));
    assert!(!window.app.drafts.values.contains_key(&key));
}

#[test]
fn messages_takes_a_path_typed_or_chosen_and_keeps_a_wrong_one_in_the_field() {
    let (mut window, id) = window(true);
    let key = DraftKey::Delivery(id, DeliveryField::Messages);
    click(&mut window, field(id, DeliveryField::Messages));
    window.type_text("/p/*/pos");
    window.key(Key::Named(Named::Enter));
    assert_eq!(stored(&window, id).messages, "/p/*/pos");
    update(&mut window.app, Action::Draft(key, "/p/[0".into()));
    update(&mut window.app, Action::Submit(key));
    assert_eq!(stored(&window, id).messages, "/p/*/pos");
    assert!(window.app.drafts.errors.contains_key(&key));
    // An address of the list takes its place, and the mark goes.
    update(&mut window.app, Action::Choose(id, "/pad/xy".into()));
    assert_eq!(stored(&window, id).messages, "/pad/xy");
    assert!(!window.app.drafts.values.contains_key(&key));
    assert!(!window.app.drafts.errors.contains_key(&key));
}

#[test]
fn hits_offers_pass_and_filter() {
    let (mut window, id) = window(true);
    assert_eq!(
        DeliveryHits::ALL,
        [DeliveryHits::Pass, DeliveryHits::Filter]
    );
    update(&mut window.app, Action::Hits(id, DeliveryHits::Filter));
    assert_eq!(stored(&window, id).hits, DeliveryHits::Filter);
    window.undo();
    assert_eq!(stored(&window, id).hits, DeliveryHits::Pass);
}

#[test]
fn the_field_counts_the_addresses_its_path_picks_as_it_is_typed() {
    let (mut window, id) = window(true);
    let passing = [
        passed("/pad/xy", 0.4),
        passed("/pad/z", 0.1),
        passed("/go", 1.0),
    ];
    take(&mut window.app, id, None, &passing);
    let state = &window.app.device_chain.delivery;
    let picked = |path| state.picked(id, path);
    assert_eq!(picked(""), Some(3));
    assert_eq!(picked("/pad"), Some(2));
    assert_eq!(picked("/nothing"), Some(0));
    assert_eq!(picked("/p["), None, "no path yet");
    assert_eq!(state.passing(id)[0].arguments, "0.40");
}

#[test]
fn send_all_lights_its_pad_by_hand_and_by_a_mapped_press_alike() {
    let lit = |window: &Window, id: DeviceId| {
        let track = delivery_of(window.app.project(), id).unwrap().0;
        let feedback = &window.app.event_feedback;
        feedback.lit(track, &send_all_event(id), Instant::now())
    };
    let (mut by_hand, id) = window(false);
    assert!(!lit(&by_hand, id));
    click(&mut by_hand, pad(id));
    assert!(lit(&by_hand, id));
    // A mapped note's command comes this way, with no press on the pad.
    let (mut mapped, id) = window(false);
    crate::edit_actions::execute(&mut mapped.app, Command::SendAll { device: id });
    assert!(lit(&mapped, id));
}

#[test]
fn map_mode_takes_what_may_be_mapped_and_a_press_there_sends_nothing() {
    use crate::map_mode::Action as Map;
    let (mut window, id) = window(true);
    let track = delivery_of(window.app.project(), id).unwrap().0;
    crate::map_mode::update(&mut window.app, Map::Toggle);
    let own = {
        let (_, device) = window.app.project().device(id).unwrap();
        let mut whole = view(&window.app, device, View::Track);
        declared(&mut whole, Size::new(EDITOR + FACE, 200.0))
    };
    let argument = |p| ControlRef::Argument(reference(track, id, p));
    for expected in [
        argument(P::ChangesOnly),
        argument(P::PassAgainOn),
        argument(P::PassAgain),
        argument(P::Resend),
        argument(P::Sent),
        argument(P::Gap),
        ControlRef::SendAll { track, device: id },
    ] {
        assert!(own.contains(&expected), "{expected:?} in {own:?}");
    }
    click(&mut window, pad(id));
    let feedback = &window.app.event_feedback;
    assert!(!feedback.lit(track, &send_all_event(id), Instant::now()));
}

#[test]
fn the_foot_says_what_came_in_and_went_out_and_every_line_fits() {
    let flow = |came_in, went_out| Some(Flow { came_in, went_out });
    assert_eq!(foot(true, flow(62, 9)), "62 in · 9 out");
    assert_eq!(foot(true, None), "Nothing has passed");
    assert_eq!(foot(false, flow(62, 9)), "Off: everything passes");
    let face = Face::canvas(detail::TEXT_SIZE as f32);
    for line in [
        foot(true, flow(12_000, 12_000)),
        foot(true, None),
        foot(false, None),
    ] {
        let room = FOOT.width - FOOT_LEFT;
        assert!(width_kept(&line, face) <= room, "{line}");
    }
}

#[test]
fn each_key_says_what_it_does() {
    assert_eq!(does(true, Some(1.0)), "again after 1 s");
    assert_eq!(does(true, Some(2.5)), "again after 2.5 s");
    assert_eq!(does(true, Some(10.0)), "again after 10 s");
    assert_eq!(does(true, None), "no repeat passes");
    assert_eq!(does(false, Some(1.0)), "repeats pass");
    assert_eq!(resends(3.0, 40.0), "\u{d7}3, 40 ms apart");
    // The longest, as wide as a key has room for.
    let face = Face::canvas(detail::TEXT_SIZE as f32);
    assert!(width_kept(&resends(4.0, 500.0), face) <= FACE - 20.0);
}

#[test]
fn what_is_typed_and_what_passed_go_with_the_device() {
    let (mut window, id) = window(true);
    let key = DraftKey::Delivery(id, DeliveryField::Messages);
    take(&mut window.app, id, None, &[passed("/a", 1.0)]);
    update(&mut window.app, Action::Draft(key, "/a".into()));
    let devices = vec![id];
    let remove = Command::Edit(ProjectEdit::RemoveDevices { devices });
    crate::edit_actions::run_edit(&mut window.app, remove);
    let _ = crate::update::update(&mut window.app, Message::CheckFieldFocus);
    assert!(window.app.device_chain.delivery.feeds.is_empty());
    assert!(!window.app.drafts.values.contains_key(&key));
}
