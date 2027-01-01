//! Live-style window regions. Visibility belongs to the GUI session, not the set.
use crate::{
    app::App,
    dividers::{self, Divider},
    focus::Focus,
    grid::Row,
    info::{self, Id},
    messages::Message,
    sidebar::ColumnView,
    status, transport,
};
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Space, column, container, mouse_area, row, tooltip};
use iced::{Border, Element, Length, Theme};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Region {
    Browser,
    /// Every open view of the Detail View at once (⌘⌥L), as Live's Show/Hide Detail View.
    Detail,
    /// One view's triangle toggle: Clip View (⌘⌥3) or Device View (⌘⌥4), as in Live 12.
    View(crate::detail_switch::View),
    Info,
    Outputs,
    /// The strip switch, Live's mixer icon (⌘⌥M): shows or hides every checked section.
    Strip,
    /// One strip section's check (Output ⌘⌥I, or Path, Mixer, Track Delay and Throughput from the menu).
    Section(Row),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) browser_open: bool,
    /// Whether the Detail View shows at all. Which of its views show is `detail_switch::open`'s
    /// to say: the selection's side, and the other one too while `both_views` is on.
    pub(crate) detail_open: bool,
    /// Clip View and Device View show together, Clip above Device, as Live 12 stacks them.
    pub(crate) both_views: bool,
    /// The view keys go to while both show; with one view, it is the one showing.
    pub(crate) focus_view: crate::detail_switch::View,
    pub(crate) info_open: bool,
    pub(crate) outputs_open: bool,
    /// The strip switch: the checked sections show only while it is on.
    pub(crate) strip_open: bool,
    /// The five sections' checks, in `Row` order.
    pub(crate) output_open: bool,
    pub(crate) path_open: bool,
    pub(crate) mixer_open: bool,
    pub(crate) track_delay_open: bool,
    pub(crate) throughput_open: bool,
    /// Startup request (`--sections-menu-open`): open the sections menu once, for screenshots.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) start_with_sections_menu: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            // Retain the compact startup layout; the Browser opens with its switch or ⌥5.
            browser_open: false,
            detail_open: true,
            both_views: false,
            focus_view: crate::detail_switch::View::Clip,
            info_open: false,
            outputs_open: true,
            strip_open: true,
            output_open: true,
            path_open: true,
            mixer_open: true,
            track_delay_open: true,
            throughput_open: true,
            #[cfg(any(test, feature = "dev-hooks"))]
            start_with_sections_menu: false,
        }
    }
}

impl State {
    /// A section's check.
    pub(crate) fn section(&self, row: Row) -> bool {
        match row {
            Row::Output => self.output_open,
            Row::Path => self.path_open,
            Row::Mixer => self.mixer_open,
            Row::TrackDelay => self.track_delay_open,
            Row::Throughput => self.throughput_open,
        }
    }

    fn section_mut(&mut self, row: Row) -> &mut bool {
        match row {
            Row::Output => &mut self.output_open,
            Row::Path => &mut self.path_open,
            Row::Mixer => &mut self.mixer_open,
            Row::TrackDelay => &mut self.track_delay_open,
            Row::Throughput => &mut self.throughput_open,
        }
    }

    /// The rows on screen: the checked sections while the strip switch is on.
    pub(crate) fn rows(&self) -> Vec<Row> {
        [
            Row::Output,
            Row::Path,
            Row::Mixer,
            Row::TrackDelay,
            Row::Throughput,
        ]
        .into_iter()
        .filter(|row| self.strip_open && self.section(*row))
        .collect()
    }

    pub(crate) fn toggle(&mut self, region: Region) {
        let open = match region {
            Region::Browser => &mut self.browser_open,
            Region::Detail => &mut self.detail_open,
            // A view's toggle needs the selection to choose its side (`detail_switch::toggle`).
            Region::View(_) => return,
            Region::Info => &mut self.info_open,
            Region::Outputs => &mut self.outputs_open,
            Region::Strip => &mut self.strip_open,
            Region::Section(row) => {
                let checked = !self.section(row);
                *self.section_mut(row) = checked;
                // Checking a section while the strip is hidden shows it, so the choice is visible.
                self.strip_open |= checked;
                return;
            }
        };
        *open = !*open;
    }
}

/// Match the base key, before Option transforms B/L into other characters.
/// Ignore auto-repeat so holding the shortcut does not flicker the region.
pub(crate) fn shortcut(key: &Key, modifiers: Modifiers, repeat: bool) -> Option<Region> {
    if repeat {
        return None;
    }
    if matches!(key.as_ref(), Key::Character("?"))
        && !modifiers.intersects(Modifiers::COMMAND | Modifiers::ALT | Modifiers::CTRL)
    {
        return Some(Region::Info);
    }
    if modifiers != Modifiers::COMMAND | Modifiers::ALT {
        return None;
    }
    match key.as_ref() {
        Key::Character("b" | "B") => Some(Region::Browser),
        Key::Character("l" | "L") => Some(Region::Detail),
        // Live 12 manual 3.12: Cmd+Option+3 toggles Clip View, Cmd+Option+4 Device View.
        Key::Character("3") => Some(Region::View(crate::detail_switch::View::Clip)),
        Key::Character("4") => Some(Region::View(crate::detail_switch::View::Devices)),
        Key::Character("r" | "R") => Some(Region::Outputs),
        Key::Character("i" | "I") => Some(Region::Section(Row::Output)),
        Key::Character("m" | "M") => Some(Region::Strip),
        _ => None,
    }
}

/// ⌘⌥T inserts an output, as it inserts a return track in Live.
pub(crate) fn insert_output_shortcut(key: &Key, modifiers: Modifiers, repeat: bool) -> bool {
    !repeat
        && modifiers == Modifiers::COMMAND | Modifiers::ALT
        && matches!(key.as_ref(), Key::Character("t" | "T"))
}

/// Use the typed character for ?, but the base key for Command-Option shortcuts.
/// A field which consumed ? keeps it as text instead of toggling the panel.
pub(crate) fn event_shortcut(
    key: &Key,
    modified_key: &Key,
    modifiers: Modifiers,
    repeat: bool,
    status: iced::event::Status,
) -> Option<Region> {
    if shortcut(modified_key, modifiers, repeat) == Some(Region::Info) {
        return (status == iced::event::Status::Ignored).then_some(Region::Info);
    }
    shortcut(key, modifiers, repeat).filter(|region| *region != Region::Info)
}

/// The command line: at most one project path. With the `dev-hooks` feature, layout switches
/// also permit unattended screenshots without synthetic keyboard input.
pub(crate) fn startup(
    args: impl IntoIterator<Item = OsString>,
) -> Result<(Option<PathBuf>, State), String> {
    #[cfg_attr(not(any(test, feature = "dev-hooks")), allow(unused_mut))]
    let mut state = State::default();
    let mut path = None;
    for arg in args {
        match arg.to_str() {
            #[cfg(any(test, feature = "dev-hooks"))]
            Some(switch) if layout_switch(&mut state, switch) => {}
            Some(switch) if switch.starts_with('-') => {
                return Err(format!("unknown option: {switch}"));
            }
            _ if path.is_none() => path = Some(PathBuf::from(arg)),
            _ => return Err("expected at most one project path".into()),
        }
    }
    Ok((path, state))
}

/// One layout switch, for screenshots: whether `switch` named one (and was applied).
#[cfg(any(test, feature = "dev-hooks"))]
fn layout_switch(state: &mut State, switch: &str) -> bool {
    match switch {
        "--collapse-browser" => state.browser_open = false,
        "--collapse-detail" => state.detail_open = false,
        "--both-views" => state.both_views = true,
        "--show-info" => state.info_open = true,
        "--collapse-outputs" => state.outputs_open = false,
        "--collapse-output" => state.output_open = false,
        "--collapse-path" => state.path_open = false,
        "--collapse-mixer" => state.mixer_open = false,
        "--collapse-track-delay" => state.track_delay_open = false,
        "--collapse-throughput" | "--collapse-timing" => state.throughput_open = false,
        "--hide-strip" => state.strip_open = false,
        "--sections-menu-open" => state.start_with_sections_menu = true,
        _ => return false,
    }
    true
}

pub(crate) fn view<'a>(
    app: &'a App,
    grid: Element<'a, Message>,
    detail: crate::view::Detail<'a>,
) -> Element<'a, Message> {
    let theme = app.theme;
    let control = container(
        row![
            toggle(
                if app.chrome.browser_open {
                    "◀"
                } else {
                    "▶"
                },
                "Browser (⌘⌥B)",
                Region::Browser,
                app.chrome.browser_open,
                theme,
            ),
            transport::view(app)
        ]
        .spacing(6),
    )
    .padding(6)
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(theme.bar_background.into()),
        ..surface(&theme)
    });

    let crate::view::Detail { clip, devices } = detail;
    // Clip View alone takes its dragged or default height; Device View its one height; both
    // stack, Clip above Device, with Device View's height under Clip View's.
    let detail_height = match (&clip, &devices) {
        (Some(_), Some(_)) => Some(
            app.dividers.clip_height()
                + dividers::THICKNESS
                + app.dividers.shown_detail_height(true).unwrap_or_default(),
        ),
        (Some(_), None) => app.dividers.shown_detail_height(false),
        (None, Some(_)) => app.dividers.shown_detail_height(true),
        (None, None) => None,
    };
    let mut main = column![focus_area(
        container(grid)
            .padding(4)
            .width(Length::Fill)
            .height(if detail_height.is_some() {
                Length::Fill
            } else {
                Length::FillPortion(3)
            })
            .style(region_style(theme, surface, app.focus == Focus::Grid)),
        Focus::Grid,
    )]
    .width(Length::Fill)
    .height(Length::Fill);
    if clip.is_some() || devices.is_some() {
        // Only Clip View resizes, by its top edge, as in Live; Device View alone keeps its height.
        main = main.push(dividers::handle(theme, Divider::Detail, clip.is_some()));
        let band_height = detail_height.map_or(Length::FillPortion(2), Length::Fixed);
        let info = app.chrome.info_open.then(|| {
            info::view(
                theme,
                &app.info,
                app.project(),
                &app.snapshot.automation,
                &info::moved_lines(app),
                &app.receivers,
                &app.presets,
            )
        });
        let clip = clip.map(|clip| detail_pane(app, clip, crate::detail_switch::View::Clip));
        let devices =
            devices.map(|devices| detail_pane(app, devices, crate::detail_switch::View::Devices));
        // Live puts the Info View at the left of the bottom band, top-aligned with the Detail View;
        // with both views, beside Device View, Clip View spanning the window above them.
        let mut lower = row![].spacing(4);
        if let Some(info) = info {
            lower = lower.push(info);
        }
        let band: Element<'a, Message> = match (clip, devices) {
            (Some(clip), Some(devices)) => column![
                container(clip).height(Length::Fixed(app.dividers.clip_height())),
                dividers::handle(theme, Divider::Detail, false),
                lower.push(devices).height(Length::Fill),
            ]
            .height(band_height)
            .into(),
            (clip, devices) => lower
                .extend(clip.into_iter().chain(devices))
                .height(band_height)
                .into(),
        };
        main = main.push(band);
    }
    // Map Mode puts the mapping list in the Browser's place, as Live does, and gives it back
    // when the mode ends.
    let column = if app.map_mode.on {
        Some((crate::map_mode::list_view(app), ColumnView::Browser))
    } else {
        let open = app.chrome.browser_open;
        open.then(|| (crate::sidebar::view(app), app.sidebar.view))
    };
    // A widget is known by its place among the others, so the workspace has the same one whether or not a
    // column stands beside it: a hand on a control there keeps it as the column comes and goes.
    let (column, handle): (Element<'a, Message>, Element<'a, Message>) = match column {
        Some((column, view)) => (
            focus_area(column, Focus::Browser),
            dividers::handle(theme, Divider::Column(view), true),
        ),
        None => (Space::new().into(), Space::new().into()),
    };
    let workspace = row![column, handle, main].height(Length::Fill);

    let mut content = column![control, workspace].spacing(4).height(Length::Fill);
    if app.chrome.info_open && !app.chrome.detail_open {
        // With the Detail View collapsed the Info View keeps its own strip.
        content = content.push(
            row![
                container(info::view(
                    theme,
                    &app.info,
                    app.project(),
                    &app.snapshot.automation,
                    &info::moved_lines(app),
                    &app.receivers,
                    &app.presets,
                ))
                .height(Length::Fixed(120.0)),
                Space::new().width(Length::Fill)
            ]
            .spacing(4),
        );
    }
    column![
        container(content)
            .padding([0, 4])
            .width(Length::Fill)
            .height(Length::Fill),
        status::view(
            &app.status,
            app.chrome,
            app.project(),
            app.controls(),
            app.theme,
            &crate::detail_switch::slots(app),
        )
    ]
    .spacing(4)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// One view of the Detail View in its region frame. A press anywhere in it gives it the keys; the
/// focus outline shows on the view that has them.
fn detail_pane<'a>(
    app: &App,
    view: Element<'a, Message>,
    which: crate::detail_switch::View,
) -> Element<'a, Message> {
    let active = app.focus == Focus::Detail && crate::detail_switch::focused(app) == which;
    mouse_area(
        container(view)
            .padding(crate::style::detail::DETAIL_INSET)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(region_style(app.theme, detail_surface, active)),
    )
    .on_press(Message::FocusDetailView(which))
    .into()
}

/// Clicking anywhere in a region, even on empty space, makes it the active region.
fn focus_area<'a>(content: impl Into<Element<'a, Message>>, focus: Focus) -> Element<'a, Message> {
    mouse_area(content)
        .on_press(Message::SetFocus(focus))
        .into()
}

pub(crate) fn toggle<'a>(
    glyph: &'static str,
    hint: &'static str,
    region: Region,
    open: bool,
    theme: crate::control::Theme,
) -> Element<'a, Message> {
    info::help(
        crate::control::tooltip(
            &theme,
            crate::style::flat(&theme, glyph)
                .on_press(Message::ToggleRegion(region))
                .style(crate::control::widgets::flat_toggle_style(
                    &theme,
                    crate::control::State {
                        lit: if open {
                            crate::control::Lit::On
                        } else {
                            crate::control::Lit::Off
                        },
                        ..Default::default()
                    },
                )),
            hint,
            // The Browser switch sits at the window's top edge. Iced clamps a Top
            // tooltip into the viewport, covering the switch instead of flipping it.
            if region == Region::Browser {
                tooltip::Position::Bottom
            } else {
                tooltip::Position::Top
            },
        ),
        match region {
            Region::Browser => Id::Browser,
            Region::Detail => Id::Detail,
            Region::View(crate::detail_switch::View::Clip) => Id::ClipViewToggle,
            Region::View(crate::detail_switch::View::Devices) => Id::DeviceViewToggle,
            Region::Info => Id::InfoView,
            Region::Outputs => Id::OutputArea,
            Region::Strip => Id::StripSwitch,
            Region::Section(Row::Output) => Id::OutputBand,
            Region::Section(Row::Path) => Id::PathBand,
            Region::Section(Row::Mixer) => Id::MixerBand,
            Region::Section(Row::TrackDelay) => Id::TrackDelayBand,
            Region::Section(Row::Throughput) => Id::ThroughputBand,
        },
    )
}

// Live 12.1 Default Dark Neutral Medium.ask, captured 2026-10-10:
// SurfaceArea #242424, SurfaceHighlight #464646, DetailViewBackground #3e3e3e.
fn surface(theme: &crate::control::Theme) -> container::Style {
    container::Style {
        background: Some(theme.surface_area.into()),
        border: Border {
            color: theme.surface_highlight,
            width: theme.pixels.line(1.0),
            radius: crate::style::detail::CORNER_VIEW.into(),
        },
        ..Default::default()
    }
}

/// The region's usual surface, with the focus outline when it is the active region.
fn region_style(
    theme: crate::control::Theme,
    base: fn(&crate::control::Theme) -> container::Style,
    active: bool,
) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        border: crate::focus::border(&theme, active),
        ..base(&theme)
    }
}

fn detail_surface(theme: &crate::control::Theme) -> container::Style {
    container::Style {
        background: Some(theme.detail_view_background.into()),
        ..surface(theme)
    }
}

#[cfg(test)]
mod bar_fit_tests;
#[cfg(test)]
mod tests;
