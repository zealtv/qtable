//! Parameter choices for the Envelopes tab, in track device order.
use crate::control::menu::{self, Check, Lead};
use crate::info::{Help, Id};
use crate::inspector::lane_model::lane_names;
use crate::messages::Message;
use iced::Element;
use qtable_engine::model::{ArgumentRef, DeviceRef, Project, TrackId};

/// One entry of a device's list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub target: ArgumentRef,
    pub label: String,
    pub laned: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DeviceItems {
    pub device: DeviceRef,
    pub name: String,
    pub items: Vec<Item>,
}

/// Every device of the track with its parameter arguments, as the choosers list them: each
/// device that answers for parameters, in the seam's order (the chain). A device
/// with no parameters (the Monitor) is left out, read from the seam: nothing in it can ever be
/// picked, so a greyed row would only add noise (decided 2026-11-30).
pub(crate) fn entries(project: &Project, track: TrackId, slot: usize) -> Vec<DeviceItems> {
    let (Some(owner), Some(clip)) = (project.track(track), project.clip(track, slot)) else {
        return vec![];
    };
    let laned = |target: &ArgumentRef| {
        clip.lanes
            .iter()
            .any(|l| l.envelope().is_some_and(|e| e.target == *target))
    };
    owner
        .hosts(&project.definitions)
        .filter(|(_, host)| !host.parameters().is_empty())
        .map(|(device, host)| DeviceItems {
            device,
            name: host.host_name().into_owned(),
            items: host
                .parameters()
                .into_iter()
                .flat_map(|parameter| {
                    let laned = &laned;
                    let key = parameter.key.clone();
                    parameter
                        .fields
                        .iter()
                        // One that takes a variable has no value of its own to draw.
                        .filter(|field| field.variable.is_none())
                        .map(|field| ArgumentRef {
                            device,
                            parameter: key.clone(),
                            field: field.key.clone().into_owned(),
                        })
                        // A control with one lane for all it takes is one entry, its first's.
                        .filter(|argument| {
                            owner.lane_target(&project.definitions, argument) == *argument
                        })
                        .map(|argument| Item {
                            label: lane_names(&project.definitions, owner, &argument).1,
                            laned: laned(&argument),
                            target: argument,
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        })
        .collect()
}

/// One row, as data, so the responsive layer can rebuild it for each size.
#[derive(Clone)]
pub(crate) struct RowSpec {
    pub(crate) label: String,
    pub(crate) led: bool,
    /// A ✓ in the check column (*Only show adjusted envelopes* or *Show other envelopes* while
    /// on).
    pub(crate) checked: bool,
    pub(crate) press: Option<crate::inspector::Message>,
    pub(crate) open: bool,
}

/// One chooser row in the shared menu row: the LED in the lead column (its room kept while
/// unlit, so names line up), the current entry highlighted.
pub(crate) fn row_button<'a>(
    theme: &crate::control::Theme,
    spec: RowSpec,
    help: Id,
) -> Element<'a, Message> {
    let RowSpec {
        label,
        led,
        checked,
        press,
        open,
    } = spec;
    menu::item(
        theme,
        menu::Item::new(label, help)
            .check(if checked { Check::Tick } else { Check::None })
            .lead(Lead::Dot(led.then_some(theme.automation_color)))
            .highlighted(open)
            .on_press_maybe(press.map(Message::Inspector)),
        |row, help| row.info(help, Message::Info),
    )
}

/// The test kind (`qtable-engine`'s `test-kinds`) lists its parameters through `ParameterHost`
/// alone: the chooser, a lane's header and its value scale need no per-kind code.
#[cfg(test)]
mod probe_tests {
    use super::*;
    use crate::inspector::lane_model::{EnvelopeRow, LaneModel, RowKind};
    use qtable_engine::model::{
        AutomationEnvelope, Axis, BeatTime, Clip, ClipId, Device, DeviceId, DeviceKind, FieldKey,
        Lane, ParameterKey, ProbeDevice, Track,
    };

    fn argument(parameter: &str) -> ArgumentRef {
        ArgumentRef {
            device: DeviceRef::Chain(DeviceId(1)),
            parameter: ParameterKey(parameter.into()),
            field: FieldKey("value".into()),
        }
    }

    fn project() -> Project {
        let mut track = Track::new(TrackId(1), "Track", 1);
        track.devices.push(Device::new(
            DeviceId(1),
            DeviceKind::Probe(ProbeDevice::default()),
        ));
        let mut clip = Clip::new(
            ClipId(1),
            "Clip",
            BeatTime(960),
            qtable_engine::model::LIVE_CLIP_PALETTE[0],
        )
        .unwrap();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: argument("mode"),
            points: vec![],
        }));
        track.slots[0].clip = Some(clip);
        Project {
            tracks: vec![track],
            ..Project::default()
        }
    }

    #[test]
    fn the_chooser_lists_both_parameters_of_the_device() {
        let project = project();
        let listed: Vec<(String, Vec<(String, bool)>)> = entries(&project, TrackId(1), 0)
            .into_iter()
            .map(|d| {
                (
                    d.name,
                    d.items.into_iter().map(|i| (i.label, i.laned)).collect(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [(
                "Probe".to_owned(),
                vec![
                    ("Device On".to_owned(), false),
                    ("Level".to_owned(), false),
                    ("Mode".to_owned(), true)
                ]
            ),]
        );
    }

    #[test]
    fn a_monitor_lists_its_device_on_alone() {
        // Device On is every chain device's first parameter (decided 2026-12-10), so a Monitor,
        // which has no other, has a lane to offer.
        use qtable_engine::model::MonitorDevice;
        let mut project = project();
        project.tracks[0].devices.insert(
            0,
            Device::new(DeviceId(2), DeviceKind::Monitor(MonitorDevice::default())),
        );
        let listed: Vec<(String, Vec<String>)> = entries(&project, TrackId(1), 0)
            .into_iter()
            .map(|d| (d.name, d.items.into_iter().map(|i| i.label).collect()))
            .collect();
        assert_eq!(
            listed[0],
            ("Monitor".to_owned(), vec!["Device On".to_owned()])
        );
        assert_eq!(listed[1].0, "Probe");
    }

    #[test]
    fn a_lane_header_and_value_scale_come_from_the_seam() {
        let project = project();
        let clip = project.clip(TrackId(1), 0).unwrap();
        let model = LaneModel::build(&project, TrackId(1), clip);
        assert_eq!(model.rows.len(), 1);
        assert_eq!(
            (model.rows[0].device.as_str(), model.rows[0].name.as_str()),
            ("Probe", "Mode")
        );
        let RowKind::Envelope(row) = &model.rows[0].kind else {
            panic!("the mode lane");
        };
        assert_eq!(row.axis, Axis::Discrete);
        assert_eq!(row.labels, ["Off", "Slow", "Fast"]);
        assert_eq!((row.min, row.max), (0.0, 2.0));
        assert_eq!(row.value_text(2.0), "Fast");
        // A parameter with no lane yet gets its row from the same description.
        let level = EnvelopeRow::of_argument(&project, TrackId(1), &argument("level"));
        assert_eq!(
            (level.axis, level.min, level.max),
            (Axis::Continuous, 0.0, 10.0)
        );
        assert!(level.labels.is_empty());
    }
}
