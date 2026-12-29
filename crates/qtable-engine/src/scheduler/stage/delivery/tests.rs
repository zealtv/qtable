//! What a Delivery's memory lets by, one message at a time.
use super::*;
use crate::model::TrackId;

const LIVE: Live = Live {
    changes_only: true,
    pass_again: None,
    resend: None,
};

fn settings(change: impl FnOnce(&mut DeliveryDevice)) -> Settings {
    let mut device = DeliveryDevice::default();
    change(&mut device);
    device.validate().unwrap();
    Settings::of(&device)
}

fn message(addr: &str, args: &[OscType]) -> OscMessage {
    OscMessage {
        addr: addr.into(),
        args: args.to_vec(),
    }
}

fn mark(kind: MessageKind) -> Mark {
    Mark {
        source: Source::Output(TrackId(1)),
        kind,
        again: false,
        ends: false,
    }
}

const VALUE: MessageKind = MessageKind::Parameter;
const HIT: MessageKind = MessageKind::Event;

/// A memory, its settings, and the instant its tests count from.
struct Rig {
    memory: Memory,
    settings: Settings,
    live: Live,
    start: Instant,
}

impl Rig {
    fn new(change: impl FnOnce(&mut DeliveryDevice)) -> Self {
        Self {
            memory: Memory::default(),
            settings: settings(change),
            live: LIVE,
            start: Instant::now(),
        }
    }

    fn at(&mut self, ms: u64, addr: &str, args: &[OscType], mark: Mark) -> bool {
        let beat = self.start + Duration::from_millis(ms);
        let message = message(addr, args);
        self.memory.admits(
            &message,
            mark,
            (beat, beat),
            &self.settings,
            self.live,
            &Origin::default(),
        )
    }

    fn value(&mut self, addr: &str, args: &[OscType]) -> bool {
        self.at(0, addr, args, mark(VALUE))
    }

    fn remembered(&self) -> Vec<&str> {
        let values = self.memory.values();
        values.map(|value| value.message.addr.as_str()).collect()
    }
}

fn float(value: f32) -> [OscType; 1] {
    [OscType::Float(value)]
}

#[test]
fn a_repeat_is_the_same_address_number_types_and_bytes() {
    let mut rig = Rig::new(|_| ());
    assert!(rig.value("/a", &float(1.0)));
    assert!(!rig.value("/a", &float(1.0)));
    assert!(rig.value("/b", &float(1.0)), "another address");
    assert!(rig.value("/a", &[OscType::Int(1)]), "another type");
    assert!(
        rig.value("/a", &[OscType::Int(1), OscType::Int(1)]),
        "one more"
    );
    assert!(rig.value("/a", &float(0.0)));
    assert!(rig.value("/a", &float(-0.0)), "other bytes");
    assert!(rig.value("/a", &float(f32::NAN)));
    assert!(!rig.value("/a", &float(f32::NAN)), "the same bytes");
    // The next number a float can hold is a change.
    assert!(rig.value("/a", &float(1.0)));
    assert!(rig.value("/a", &float(1.0f32.next_up())));
}

#[test]
fn one_thing_that_changed_is_compared_with_the_last_let_through() {
    let mut rig = Rig::new(|_| ());
    for (value, passes) in [(1.0, true), (2.0, true), (1.0, true), (1.0, false)] {
        assert_eq!(rig.value("/a", &float(value)), passes, "{value}");
    }
}

#[test]
fn a_message_without_arguments_always_passes() {
    let mut rig = Rig::new(|d| d.hits = DeliveryHits::Filter);
    // A hit without arguments may leave as a lone Nil or Impulse, by its trigger.
    for arguments in [&[][..], &[OscType::Nil], &[OscType::Inf]] {
        for kind in [VALUE, HIT, HIT, VALUE] {
            assert!(rig.at(0, "/bang", arguments, mark(kind)), "{arguments:?}");
        }
    }
    assert!(rig.remembered().is_empty());
    let more = [OscType::Nil, OscType::Nil];
    assert!(rig.at(0, "/bang", &more, mark(HIT)));
    assert!(!rig.at(0, "/bang", &more, mark(HIT)), "that is a value");
}

#[test]
fn key_arguments_tell_apart_what_one_address_carries() {
    let point = |id: i32, x: f32| [OscType::Int(id), OscType::Float(x)];
    let mut one = Rig::new(|_| ());
    let mut keyed = Rig::new(|d| d.key_arguments = 1);
    // Two points standing still, by turns: with no key each looks like a change.
    for round in 0..3 {
        for id in 1..=2 {
            assert!(one.value("/p", &point(id, 0.5)));
            assert_eq!(keyed.value("/p", &point(id, 0.5)), round == 0, "{id}");
        }
    }
    assert!(keyed.value("/p", &point(2, 0.6)));
    assert!(!keyed.value("/p", &point(1, 0.5)));
}

#[test]
fn pass_again_lets_a_repeat_by_once_its_time_has_gone() {
    let mut rig = Rig::new(|_| ());
    rig.live.pass_again = Some(Duration::from_millis(100));
    let mut passes = |ms| rig.at(ms, "/a", &float(1.0), mark(VALUE));
    assert!(passes(0));
    assert!(!passes(50));
    // Counted from the last one let through, not the last one that came.
    assert!(passes(100));
    assert!(!passes(150));
    assert!(passes(200));
}

#[test]
fn a_value_said_again_on_purpose_passes_and_counts_as_said() {
    let mut rig = Rig::new(|_| ());
    rig.live.pass_again = Some(Duration::from_millis(100));
    let again = Mark {
        again: true,
        ..mark(VALUE)
    };
    assert!(rig.at(0, "/a", &float(1.0), mark(VALUE)));
    assert!(rig.at(60, "/a", &float(1.0), again));
    assert!(!rig.at(120, "/a", &float(1.0), mark(VALUE)));
}

#[test]
fn with_changes_only_off_everything_passes_and_is_remembered() {
    let mut rig = Rig::new(|_| ());
    rig.live.changes_only = false;
    assert!(rig.value("/a", &float(1.0)));
    assert!(rig.value("/a", &float(1.0)));
    assert_eq!(rig.remembered(), ["/a"]);
    rig.live.changes_only = true;
    assert!(!rig.value("/a", &float(1.0)), "it knew");
}

#[test]
fn what_the_pick_does_not_name_passes_and_is_not_remembered() {
    let mut rig = Rig::new(|d| d.messages = "/p/*/pos".into());
    for _ in 0..2 {
        assert!(rig.value("/other", &float(1.0)));
    }
    assert!(rig.value("/p/1/pos", &float(1.0)));
    assert!(!rig.value("/p/1/pos", &float(1.0)));
    assert_eq!(rig.remembered(), ["/p/1/pos"]);
}

#[test]
fn a_hit_passes_and_the_value_after_it_too() {
    let mut rig = Rig::new(|_| ());
    assert!(rig.value("/a", &float(1.0)));
    for _ in 0..2 {
        assert!(rig.at(0, "/a", &float(9.0), mark(HIT)));
    }
    // The receiver stands at 9 now: the value it had before is news.
    assert!(rig.value("/a", &float(1.0)));
    assert!(!rig.value("/a", &float(1.0)));
}

#[test]
fn hits_under_filter_are_filtered_and_never_said_again() {
    let mut rig = Rig::new(|d| d.hits = DeliveryHits::Filter);
    assert!(rig.at(0, "/kick", &float(1.0), mark(HIT)));
    assert!(!rig.at(0, "/kick", &float(1.0), mark(HIT)));
    assert!(rig.value("/level", &float(0.5)));
    assert_eq!(rig.remembered(), ["/level"]);
}

#[test]
fn what_it_remembers_is_the_last_of_each_in_the_order_they_first_came() {
    let mut rig = Rig::new(|_| ());
    for (addr, value) in [("/b", 1.0), ("/a", 2.0), ("/b", 3.0)] {
        assert!(rig.value(addr, &float(value)));
    }
    let keys: Vec<_> = rig.memory.values().map(|value| value.key).collect();
    let values = keys
        .into_iter()
        .map(|key| rig.memory.value(key).unwrap().message);
    let values: Vec<_> = values.cloned().collect();
    assert_eq!(
        values,
        [message("/b", &float(3.0)), message("/a", &float(2.0))]
    );
}

#[test]
fn forgetting_lets_everything_by_once_more() {
    let mut rig = Rig::new(|_| ());
    assert!(rig.value("/a", &float(1.0)));
    rig.memory.forget();
    assert!(rig.remembered().is_empty());
    assert!(rig.value("/a", &float(1.0)));
    assert!(!rig.value("/a", &float(1.0)));
}

#[test]
fn a_change_of_its_settings_forgets_only_what_they_no_longer_hold() {
    let fill = |rig: &mut Rig| {
        assert!(rig.value("/a/1", &float(1.0)));
        assert!(rig.value("/b/1", &float(1.0)));
    };
    let mut rig = Rig::new(|_| ());
    fill(&mut rig);
    let narrower = settings(|d| d.messages = "/a/*".into());
    rig.memory.follow(&rig.settings, &narrower);
    assert_eq!(rig.remembered(), ["/a/1"]);

    let mut rig = Rig::new(|_| ());
    fill(&mut rig);
    rig.memory
        .follow(&rig.settings, &settings(|d| d.hits = DeliveryHits::Filter));
    assert_eq!(rig.remembered().len(), 2, "the same keys");
    rig.memory
        .follow(&rig.settings, &settings(|d| d.key_arguments = 1));
    assert!(rig.remembered().is_empty(), "keys of another make");
}

#[test]
fn past_its_room_the_first_met_is_forgotten() {
    let mut rig = Rig::new(|_| ());
    for n in 0..=MAX_KEYS {
        assert!(rig.value(&format!("/{n}"), &float(1.0)));
    }
    assert_eq!(rig.memory.entries.len(), MAX_KEYS);
    assert_eq!(rig.memory.order.len(), MAX_KEYS);
    assert!(!rig.value("/1", &float(1.0)));
    assert!(rig.value("/0", &float(1.0)), "forgotten, so it passes");
    assert_eq!(rig.memory.entries.len(), MAX_KEYS);
}

/// A Resend of `copies` more, 40 ms apart.
fn resend(copies: u8) -> Option<Resend> {
    let gap = Duration::from_millis(40);
    Some(Resend { copies, gap })
}

impl Rig {
    /// The copies said by `ms`, as the frames say them: the address and the first argument of each.
    fn copies(&mut self, ms: u64) -> Vec<(String, OscType)> {
        let at = self.start + Duration::from_millis(ms);
        let mut said = Vec::new();
        while let Some(key) = self.memory.take_copy(at) {
            self.memory.copied(key, at, self.live.resend);
            if let Some(message) = self.memory.value(key).map(|value| value.message) {
                said.push((message.addr.clone(), message.args[0].clone()));
            }
        }
        said
    }
}

#[test]
fn a_value_that_went_on_is_said_again_a_gap_apart_and_no_more() {
    for copies in 1..=3 {
        let mut rig = Rig::new(|_| ());
        rig.live.resend = resend(copies);
        assert!(rig.at(0, "/a", &float(0.5), mark(VALUE)));
        assert!(!rig.at(10, "/a", &float(0.5), mark(VALUE)), "dropped");
        let said: Vec<_> = (0..=300).filter(|ms| !rig.copies(*ms).is_empty()).collect();
        assert_eq!(said, [40, 80, 120][..usize::from(copies)]);
        assert_eq!(rig.memory.next_copy(), None);
    }
}

#[test]
fn a_newer_value_takes_the_older_ones_copies_with_it() {
    let mut rig = Rig::new(|_| ());
    rig.live.resend = resend(1);
    for ms in 0..50 {
        // Every 20 ms: sooner than a copy is due.
        rig.at(ms * 20, "/a", &float(ms as f32), mark(VALUE));
        assert_eq!(rig.copies(ms * 20), []);
        assert_eq!(rig.memory.waiting.len(), 1, "one place for the key");
    }
    assert_eq!(rig.copies(1019), []);
    let last = ("/a".to_owned(), OscType::Float(49.0));
    assert_eq!(rig.copies(1020), [last]);
}

#[test]
fn what_is_said_again_on_purpose_makes_no_copies_and_ends_those_of_another_value() {
    let again = Mark {
        again: true,
        ..mark(VALUE)
    };
    let mut rig = Rig::new(|_| ());
    rig.live.resend = resend(1);
    rig.at(0, "/a", &float(0.5), again);
    assert_eq!(rig.copies(500), []);
    // A Refresh of the value that is being said again leaves it so.
    rig.at(1000, "/a", &float(0.7), mark(VALUE));
    rig.at(1010, "/a", &float(0.7), again);
    assert_eq!(rig.copies(1040).len(), 1);
    rig.at(2000, "/a", &float(0.8), mark(VALUE));
    rig.at(2010, "/a", &float(0.9), again);
    assert_eq!(rig.copies(3000), []);
}

#[test]
fn no_copy_is_made_of_a_hit_an_empty_message_or_one_not_picked() {
    for hits in DeliveryHits::ALL {
        let mut rig = Rig::new(|d| (d.hits, d.messages) = (hits, "/a".into()));
        rig.live.resend = resend(3);
        assert!(rig.at(0, "/a", &float(1.0), mark(HIT)));
        assert!(rig.at(0, "/a/b", &[], mark(VALUE)));
        assert!(rig.at(0, "/b", &float(1.0), mark(VALUE)));
        assert_eq!(rig.copies(1000), [], "{hits:?}");
        // A hit has told the receiver something newer than the value waiting to be said again.
        rig.at(1000, "/a", &float(2.0), mark(VALUE));
        rig.at(1010, "/a", &float(3.0), mark(HIT));
        assert_eq!(rig.copies(2000), [], "{hits:?}");
    }
}

#[test]
fn forgetting_and_switching_resend_off_end_the_copies() {
    let mut rig = Rig::new(|_| ());
    rig.live.resend = resend(3);
    rig.value("/a", &float(1.0));
    rig.memory.forget();
    assert_eq!(rig.copies(1000), []);
    rig.at(1000, "/a", &float(2.0), mark(VALUE));
    let key = rig
        .memory
        .take_copy(rig.start + Duration::from_millis(1040));
    let now = rig.start + Duration::from_millis(1040);
    rig.memory.copied(key.unwrap(), now, None);
    assert_eq!(rig.memory.next_copy(), None);
}

#[test]
fn a_shorter_gap_holds_from_the_next_value_on() {
    let mut rig = Rig::new(|_| ());
    rig.live.resend = resend(1);
    rig.at(0, "/a", &float(1.0), mark(VALUE));
    rig.live.resend = Some(Resend {
        copies: 1,
        gap: Duration::from_millis(5),
    });
    rig.at(10, "/a", &float(2.0), mark(VALUE));
    assert_eq!(rig.copies(14), []);
    assert_eq!(rig.copies(15).len(), 1);
    assert_eq!(rig.copies(1000), [], "nor again at the older time");
}

#[test]
fn a_copy_does_not_put_off_pass_again() {
    let mut rig = Rig::new(|_| ());
    rig.live.pass_again = Some(Duration::from_secs(1));
    rig.live.resend = resend(2);
    rig.at(0, "/a", &float(1.0), mark(VALUE));
    assert_eq!(rig.copies(40).len() + rig.copies(80).len(), 2);
    assert!(rig.at(1000, "/a", &float(1.0), mark(VALUE)));
}

/// What `device`'s stream says, by its output `key`.
fn of_stream(device: u64, key: &str, kind: MessageKind) -> Mark {
    Mark {
        source: Source::generator(TrackId(1), DeviceId(device), key),
        ..mark(kind)
    }
}

#[test]
fn an_end_forgets_its_devices_point_and_nothing_else() {
    let point = |id: OscType, x: f32| [id, OscType::Float(x)];
    let update = |device| of_stream(device, "update", VALUE);
    let fill = |rig: &mut Rig| {
        rig.live.resend = resend(1);
        assert!(rig.at(0, "/pt", &point(OscType::Float(2.0), 0.5), update(7)));
        assert!(rig.at(0, "/pt", &point(OscType::Int(3), 0.5), update(7)));
        assert!(rig.at(0, "/other", &point(OscType::Int(2), 0.5), update(8)));
        assert!(rig.at(0, "/slider", &point(OscType::Int(2), 0.5), mark(VALUE)));
    };
    let end = |rig: &mut Rig, arguments: &[OscType], whole| {
        let source = of_stream(7, "end", HIT).source;
        rig.memory
            .end(source, &message("/pt/clear", arguments), whole);
    };
    // The point's own, though the End names it as an Int and the value as a Float.
    let mut rig = Rig::new(|d| d.key_arguments = 1);
    fill(&mut rig);
    end(&mut rig, &[OscType::Int(2)], false);
    assert_eq!(rig.remembered(), ["/pt", "/other", "/slider"]);
    assert_eq!(rig.copies(40).len(), 3);
    // It may come again, and is remembered as any is.
    let back = point(OscType::Float(2.0), 0.5);
    assert!(rig.at(50, "/pt", &back, update(7)));
    assert!(!rig.at(60, "/pt", &back, update(7)));
    assert_eq!(rig.remembered().len(), 4);
    // An End that names none, and one of a device that says all its points at once.
    for (arguments, whole) in [(&[][..], false), (&[OscType::Int(99)], true)] {
        let mut rig = Rig::new(|d| d.key_arguments = 1);
        fill(&mut rig);
        end(&mut rig, arguments, whole);
        assert_eq!(rig.remembered(), ["/other", "/slider"], "{arguments:?}");
        assert!(rig.at(50, "/pt", &back, update(7)));
        assert_eq!(rig.remembered().len(), 3);
    }
    // With no key it remembers the last of all the points, which goes if that is the one.
    for (id, stays) in [(2, true), (3, false)] {
        let mut rig = Rig::new(|_| ());
        fill(&mut rig);
        end(&mut rig, &[OscType::Int(id)], false);
        assert_eq!(rig.remembered().contains(&"/pt"), stays, "{id}");
    }
}

#[test]
fn the_points_it_knows_are_no_more_than_its_keys() {
    let mut rig = Rig::new(|_| ());
    let update = of_stream(7, "update", VALUE);
    for id in 0..100 {
        assert!(rig.at(0, "/pt", &[OscType::Int(id)], update));
    }
    assert_eq!(rig.memory.points.len(), 1, "one key, one point");
    let mut rig = Rig::new(|d| d.key_arguments = 1);
    for id in 0..=MAX_KEYS as i32 {
        assert!(rig.at(0, "/pt", &[OscType::Int(id)], update));
    }
    assert_eq!(rig.memory.points.len(), MAX_KEYS);
}

#[test]
fn after_a_doubt_each_value_passes_once_and_stays_to_be_said_again() {
    let mut rig = Rig::new(|_| ());
    rig.live.resend = resend(1);
    assert!(rig.value("/a", &float(1.0)));
    rig.memory.doubt();
    assert_eq!(rig.remembered(), ["/a"]);
    assert_eq!(rig.copies(40).len(), 1, "the copy may repair it");
    assert!(rig.value("/a", &float(1.0)));
    assert!(!rig.value("/a", &float(1.0)));
}
