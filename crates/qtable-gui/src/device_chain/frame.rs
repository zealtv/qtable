//! Shared device geometry; faces supply only their body.
use super::Action;
use crate::control::measure::{self, Face};
use crate::control::pixels::{Canvas, Frame, Pixels};
use crate::control::theme::ink_on;
use crate::control::{Activator, Control, ControlKind, Launch, Look, sine};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::ControlId;
use crate::info::{Help, Id};
use crate::sidebar::modulation;
use crate::{app::App, messages::Message, style::detail};
use iced::widget::canvas::{Geometry, Program};
use iced::widget::{Space, button, column, container, row, text};
use iced::{Border, Color, Element, Length, Point, Rectangle, Renderer, mouse};
use qtable_engine::model::Device;

fn framed<'a>(
    app: &App,
    width: f32,
    title: Element<'a, Message>,
    body: Element<'a, Message>,
) -> Element<'a, Message> {
    let theme = app.theme;
    container(column![title, body])
        .width(width)
        .height(Length::Fill)
        .max_height(detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT)
        .style(move |_| container::Style {
            background: Some(theme.detail_view_background.into()),
            border: Border {
                color: theme.control_contrast_frame,
                width: theme.pixels.line(1.0),
                radius: crate::style::detail::CORNER_DEVICE.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The name as the title bar of a device this wide shows it: on one line, whole or ending in `…`
/// where the room between the activator and the button at the end runs out. The button's box keeps 6
/// points clear before its drawn triangle, as much as the title's own spacing, so the name may
/// reach the box: "Control Surface" needs 2 points of them on a folded Surface.
fn shown_name(name: &str, device_width: f32) -> String {
    let taken = 2.0 * detail::DEVICE_TITLE_INSET
        + detail::DEVICE_TITLE_SPACING
        + detail::DEVICE_ACTIVATOR_SIZE
        + detail::DEVICE_DISCLOSURE_SIZE;
    measure::fit_ellipsis_kept(
        name,
        device_width - taken,
        Face::canvas(detail::TEXT_SIZE as f32),
    )
}

pub(super) fn device<'a>(app: &'a App, device: &'a Device, location: View) -> Element<'a, Message> {
    let id = device.id;
    let width = super::face::width(device, &app.project().definitions);
    let name: Element<'a, Message> =
        if app.device_chain.renaming == Some(super::Renaming::Device(id)) {
            // The field has a frame of its own, so it stands off the button at the end.
            container(
                crate::style::input(&app.theme, "Device name", &app.device_chain.draft)
                    .id(super::rename_id(&super::Renaming::Device(id)))
                    .size(detail::TEXT_SIZE)
                    .padding([0, 4])
                    .on_input(|s| Message::Device(Action::Draft(s)))
                    .on_submit(Message::Device(Action::CommitRename)),
            )
            .padding(iced::Padding::ZERO.right(detail::DEVICE_TITLE_SPACING))
            .into()
        } else {
            text(shown_name(&device.name, width))
                .size(detail::TEXT_SIZE)
                .wrapping(text::Wrapping::None)
                .into()
        };
    let theme = app.theme;
    // The switch shows Device On as playback has it, with the automation LED while an envelope
    // drives it, as any automated control does.
    let field = app
        .project()
        .device(id)
        .map(|(track, _)| super::device_on_field(track.id, device));
    let mark = field.as_ref().and_then(|field| {
        crate::parameter_gesture::mark(crate::parameter_gesture::automation_state(app, field))
    });
    let activator = crate::control::automation_mark::automation_mark(
        app.controls().activator(
            Control::new(
                ControlId::action(View::Track, "device-on", ControlOwner::Device(id)),
                Id::DeviceActivator,
                Activator,
            )
            .lit(super::shown_on(app, device))
            // Declared so Map Mode lights the switch and a mapping can toggle Device On.
            .drives_when(
                field
                    .clone()
                    .map(qtable_engine::model::ControlRef::Argument),
            ),
            Message::Device(Action::Toggle(id)),
        ),
        mark,
        &app.theme,
    );
    let selected = app.selection.devices.contains(&id);
    let ink = if selected {
        ink_on(&app.theme, app.theme.selection_background)
    } else {
        theme.control_foreground
    };
    let title = container(
        row![
            activator,
            Space::new().width(detail::DEVICE_TITLE_SPACING),
            container(name).width(Length::Fill),
            at_its_end(app, device, location, ink),
        ]
        .align_y(iced::Alignment::Center),
    )
    .padding([0.0, detail::DEVICE_TITLE_INSET])
    .height(detail::DEVICE_TITLE_HEIGHT)
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(
            if selected {
                app.theme.selection_background
            } else {
                theme.device_title_background
            }
            .into(),
        ),
        text_color: Some(ink),
        border: crate::control::device_layout::strip_border(crate::style::detail::CORNER_DEVICE),
        ..Default::default()
    });
    framed(
        app,
        width,
        title.into(),
        super::face::view(app, device, location),
    )
}

/// The button at the right end of a title: ▶ opens a device. A modulator has no open part, and its settings are in the
/// Mod tab: it has the key to that there.
fn at_its_end<'a>(app: &App, device: &Device, location: View, ink: Color) -> Element<'a, Message> {
    let (id, theme) = (device.id, app.theme);
    let side = detail::DEVICE_DISCLOSURE_SIZE;
    let (name, face, ground, press, help) = if super::opens(device) {
        let face = Canvas::new(
            theme.pixels,
            Disclosure {
                pixels: theme.pixels,
                expanded: device.expanded,
                ink,
            },
        );
        let press = Message::Device(Action::Fold(id));
        let face = Element::from(face.width(side).height(side));
        ("device-fold", face, None, press, Id::SurfaceFold)
    } else {
        let lit = modulation::shown_modulator(app) == Some(id);
        let ground = lit.then_some(theme.modulation);
        let ink = ground.map_or(ink, |ground| ink_on(&theme, ground));
        let pixels = theme.pixels;
        let face = Canvas::new(pixels, Wave { pixels, ink });
        let press = modulation::show_modulator(id);
        let face = Element::from(face.width(side).height(side));
        ("device-mod", face, ground, press, Id::ModulatorKey)
    };
    let key = button(face)
        .width(side)
        .height(side)
        .padding(0)
        .style(move |_, _| button::Style {
            background: ground.map(Into::into),
            text_color: ink,
            ..Default::default()
        })
        .on_press(press)
        .info(help, Message::Info);
    let control = ControlId::action(location, name, ControlOwner::Device(id));
    app.controls().wrap(control, false, key)
}

/// The sine in the middle of the key.
struct Wave {
    pixels: Pixels,
    ink: Color,
}

impl<M> Program<M> for Wave {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.pixels, bounds.size());
        let at = Point::new(
            (bounds.width - sine::SIZE.width) / 2.0,
            (bounds.height - sine::SIZE.height) / 2.0,
        );
        for area in sine::drawn(self.pixels, at) {
            frame.fill_rectangle(area.position(), area.size(), self.ink);
        }
        vec![frame.into_geometry()]
    }
}

struct Disclosure {
    pixels: Pixels,
    expanded: bool,
    ink: Color,
}

impl<M> Program<M> for Disclosure {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.pixels, bounds.size());
        if self.expanded {
            frame.translate(iced::Vector::new(bounds.width, bounds.height));
            frame.rotate(std::f32::consts::PI);
        }
        Launch { follow: false }.paint(
            &mut frame,
            Rectangle::with_size(bounds.size()),
            &Look::glyph(Color::TRANSPARENT, self.ink),
        );
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Size;
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Layout, layout, renderer::Headless};
    use qtable_engine::edit::{DefinitionEdit, ProjectEdit};
    use qtable_engine::engine::{Command, Engine};
    use qtable_engine::model::{FieldType, NewDevice};

    fn pixels(mut widget: Element<'_, Message>) -> Vec<u8> {
        let mut renderer = crate::grid::test_renderer();
        let mut tree = Tree::new(&widget);
        let size = Size::new(1000.0, 189.0);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        widget.as_widget().draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(size),
        );
        renderer.screenshot(Size::new(1000, 189), 1.0, Color::BLACK)
    }

    #[test]
    fn device_and_cell_strips_share_a_clear_step_above_the_body() {
        let mut app = App::new(
            Engine::new(crate::files::new_project()).unwrap(),
            "120".into(),
            None,
        );
        let track = app.project().tracks[0].id;
        crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
        let id = app.project().track(track).unwrap().devices[0].id;
        for parameter in [false, true] {
            let _ = crate::update::update(
                &mut app,
                Message::Device(Action::Surface(super::super::surface_face::Action::Add(
                    id, parameter,
                ))),
            );
            if !parameter {
                let entry = super::super::surface_face::surface(&app, id)
                    .unwrap()
                    .1
                    .events()[0]
                    .key
                    .clone();
                let add = DefinitionEdit::AddField {
                    entry,
                    value_type: FieldType::Float,
                };
                let add = ProjectEdit::edit_definition_of(app.project(), id, add).unwrap();
                crate::edit_actions::run_edit(&mut app, Command::Edit(add));
            }
        }
        let _ = crate::update::update(&mut app, Message::Device(Action::Fold(id)));
        app.selection.devices.clear();
        let theme = app.theme;
        assert_eq!(
            theme.device_title_background.into_rgba8(),
            [86, 86, 86, 255]
        );
        assert!(theme.device_title_background.r / theme.detail_view_background.r > 1.38);
        let check = |image: &[u8], x: usize, y: usize, colour: Color| {
            let at = (y * 1000 + x) * 4;
            assert_eq!(&image[at..at + 4], colour.into_rgba8(), "at {x},{y}");
        };
        let image = pixels(device(
            &app,
            app.project().device(id).unwrap().1,
            View::Track,
        ));
        check(&image, 80, 2, theme.device_title_background);
        check(&image, 2, 100, theme.detail_view_background);
        // No cell has a strip: a parameter's name stands on the ground its control does, and an
        // event's control stands at the top, over its pad.
        for (x, y) in [(128, 42), (128, 59), (6, 42)] {
            check(&image, x, y, theme.detail_view_background);
        }
    }

    /// Every text a device lays out, with its box.
    #[derive(Default)]
    struct Texts(Vec<(String, Rectangle)>);

    impl Operation for Texts {
        fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
            children(self);
        }

        fn text(&mut self, _: Option<&iced::widget::Id>, bounds: Rectangle, text: &str) {
            self.0.push((text.to_owned(), bounds));
        }
    }

    /// The title's text and its box: the first text the frame holds.
    fn title(app: &App, id: qtable_engine::model::DeviceId) -> (String, Rectangle) {
        let renderer = crate::grid::test_renderer();
        let mut widget = device(app, app.project().device(id).unwrap().1, View::Track);
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(2000.0, 189.0)),
        );
        let mut texts = Texts::default();
        widget
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut texts);
        texts.0.swap_remove(0)
    }

    #[test]
    fn every_title_stays_on_one_line_clear_of_the_fold_triangle() {
        let long = "Projector wall, left bank and the floor lamps ".repeat(8);
        let mut app = App::new(
            Engine::new(crate::files::new_project()).unwrap(),
            "120".into(),
            None,
        );
        let track = app.project().tracks[0].id;
        for kind in [
            NewDevice::Surface,
            NewDevice::Triggers,
            NewDevice::Particles,
            NewDevice::Monitor,
        ] {
            crate::edit_actions::run_edit(
                &mut app,
                Command::Edit(ProjectEdit::AddDevice {
                    track,
                    kind,
                    at: None,
                }),
            );
        }
        let devices: Vec<_> = app.project().tracks[0]
            .devices
            .iter()
            .map(|d| (d.id, d.name.clone()))
            .collect();
        assert_eq!(devices.len(), 4);
        let line = title(&app, devices[3].0).1.height;
        assert!(line < detail::DEVICE_TITLE_HEIGHT);
        for (id, own) in devices {
            for expanded in [true, false] {
                let edit = ProjectEdit::SetDeviceExpanded {
                    device: id,
                    expanded,
                };
                crate::edit_actions::run_edit(&mut app, Command::Edit(edit));
                for name in [own.as_str(), long.trim_end()] {
                    let edit = ProjectEdit::RenameDevice {
                        device: id,
                        name: name.to_owned(),
                    };
                    crate::edit_actions::run_edit(&mut app, Command::Edit(edit));
                    let what = format!("{own}, expanded {expanded}: {name}");
                    let (shown, bounds) = title(&app, id);
                    assert_eq!(bounds.height, line, "one line: {what}");
                    let stored = app.project().device(id).unwrap().1;
                    // The fold button's box, 6 points clear before the triangle drawn in it.
                    let fold = super::super::face::width(stored, &app.project().definitions)
                        - detail::DEVICE_TITLE_INSET
                        - detail::DEVICE_DISCLOSURE_SIZE;
                    assert!(
                        bounds.x + measure::width(&shown, Face::canvas(detail::TEXT_SIZE as f32))
                            <= fold,
                        "clear of the triangle: {what}"
                    );
                    if name == own {
                        assert_eq!(shown, own, "a default name shows whole: {what}");
                    }
                    match shown.strip_suffix(measure::ELLIPSIS) {
                        Some(start) => assert!(name.starts_with(start), "{what}: {shown}"),
                        None => assert_eq!(shown, name, "{what}"),
                    }
                    assert_eq!(stored.name, name, "the name itself is kept whole");
                }
                assert!(title(&app, id).0.ends_with(measure::ELLIPSIS));
            }
        }
    }

    /// The title's activator, rename field and fold button stand where they always have, and the
    /// triangle is drawn 6 points inside its button, which is the room a name leaves before it.
    #[test]
    fn a_titles_controls_stay_where_they_were() {
        let mut app = App::new(
            Engine::new(crate::files::new_project()).unwrap(),
            "120".into(),
            None,
        );
        let track = app.project().tracks[0].id;
        crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
        let id = app.project().tracks[0].devices[0].id;
        let edit = ProjectEdit::SetDeviceExpanded {
            device: id,
            expanded: false,
        };
        crate::edit_actions::run_edit(&mut app, Command::Edit(edit));
        let stored = app.project().device(id).unwrap().1;
        assert_eq!(
            super::super::face::width(stored, &app.project().definitions),
            126.0
        );
        // Each child of the title's row, in order: across from the device's left edge, and how wide.
        // Then the innermost box of the name's place: its text, or its rename field.
        let boxes = |app: &App| -> Vec<(f32, f32)> {
            let mut widget = device(app, app.project().device(id).unwrap().1, View::Track);
            let mut tree = Tree::new(&widget);
            let node = widget.as_widget_mut().layout(
                &mut tree,
                &crate::grid::test_renderer(),
                &layout::Limits::new(Size::ZERO, Size::new(2000.0, 189.0)),
            );
            let mut layout = Layout::new(&node);
            // The frame, its column, the title strip, its row.
            while layout.children().count() < 4 {
                layout = layout.children().next().expect("the title's row");
            }
            let mut name = layout.children().nth(2).expect("the name's place");
            while let Some(inner) = name.children().next() {
                name = inner;
            }
            let children = layout.children().map(|child| child.bounds());
            children
                .chain([name.bounds()])
                .map(|b| (b.x, b.width))
                .collect()
        };
        let shown = boxes(&app);
        assert_eq!((shown[0], shown[3]), ((6.0, 12.0), (100.0, 20.0)));
        app.device_chain.renaming = Some(crate::device_chain::Renaming::Device(id));
        let renaming = boxes(&app);
        assert_eq!(renaming[..4], shown[..4]);
        // The field's text sits inside its frame, 4 points in from either side.
        assert_eq!(renaming[4], (28.0, 62.0), "the field, from 24 to 94");
        let triangle = pixels(
            Canvas::new(
                app.theme.pixels,
                Disclosure {
                    pixels: app.theme.pixels,
                    expanded: false,
                    ink: Color::WHITE,
                },
            )
            .width(detail::DEVICE_DISCLOSURE_SIZE)
            .height(detail::DEVICE_DISCLOSURE_SIZE)
            .into(),
        );
        let drawn = |x: usize| (0..20).any(|y| triangle[(y * 1000 + x) * 4] > 0);
        assert_eq!((0..20).find(|&x| drawn(x)), Some(6));
    }
}
