//! GUI host for the headless remote hub. The wake subscription is independent of redraws.
mod ports_panel;
mod settings;
mod wake;

use qtable_remote::{Drain, Envelope, Ingress, MappingResolver, MidiPorts, PortSnapshot, Router};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(test)]
pub(crate) use ports_panel::switch;
pub(crate) use ports_panel::{indicator, tab};
pub(crate) use wake::subscription;

const ACTIVITY_DECAY: Duration = Duration::from_millis(150);
const DEBUG_LOG_LIMIT: usize = 128;

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Wake,
    SetRemote(String, bool),
    Error(String),
}

pub(crate) struct State {
    pub ingress: Arc<Ingress>,
    /// Physical key (iced's unmodified key) to the typed character it pressed.
    pub held_keys: HashMap<String, String>,
    pub router: Router,
    pub ports: PortSnapshot,
    pub runtime: Option<MidiPorts>,
    settings: settings::Settings,
    settings_path: Option<PathBuf>,
    pub activity: u64,
    pub last_activity: Option<Instant>,
    pub debug_log: VecDeque<Envelope>,
    debug_print: bool,
    /// A capture's stand-in ports: the hardware snapshot does not replace them.
    #[cfg(any(test, feature = "dev-hooks"))]
    held_ports: bool,
}

impl Default for State {
    fn default() -> Self {
        let mut router = Router::default();
        router.subscribe(MappingResolver::default());
        Self {
            ingress: Arc::default(),
            held_keys: HashMap::new(),
            router,
            ports: PortSnapshot::default(),
            runtime: None,
            settings: settings::Settings::default(),
            settings_path: None,
            activity: 0,
            last_activity: None,
            debug_log: VecDeque::new(),
            debug_print: false,
            #[cfg(any(test, feature = "dev-hooks"))]
            held_ports: false,
        }
    }
}

/// The settings file, whether or not it exists; `None` where the system names no place for it.
pub(crate) fn settings_file() -> Option<PathBuf> {
    settings::location().ok().map(|location| location.current)
}

/// The zoom to open the window at, read before there is an app to ask. A file that can't be read is
/// reported when the app starts.
pub(crate) fn saved_zoom() -> crate::zoom::Zoom {
    settings::location()
        .and_then(|location| settings::load(&location))
        .ok()
        .and_then(|settings| crate::zoom::Zoom::of_percent(settings.display.zoom))
        .unwrap_or_default()
}

impl State {
    /// Only the actual app boot starts hardware I/O; App::new stays deterministic for tests.
    pub fn start(&mut self) -> Result<(), String> {
        let location = settings::location()?;
        let settings = settings::load(&location);
        if let Ok(settings) = &settings {
            self.settings = settings.clone();
            self.settings_path = Some(location.current);
        }
        self.debug_print = std::env::var_os("QTABLE_MIDI_DEBUG").is_some();
        self.runtime = Some(
            MidiPorts::start(self.ingress.clone(), self.settings.midi.remote.clone())
                .map_err(|error| format!("Could not start MIDI input: {error}"))?,
        );
        settings.map(|_| ())
    }

    pub fn set_remote(&mut self, name: String, enabled: bool) -> Result<(), String> {
        self.settings.midi.remote.insert(name.clone(), enabled);
        if let Some(runtime) = &self.runtime {
            runtime.set_remote(name, enabled);
        }
        let path = self
            .settings_path
            .as_deref()
            .ok_or("Settings could not be loaded; changes apply for this session only")?;
        settings::save(path, &self.settings)
    }

    /// The saved meter kind (the settings file lives here with MIDI's; this is its Display
    /// section).
    pub fn meter(&self) -> crate::meter_setting::MeterChoice {
        self.settings.display.meter
    }

    /// Choose the meter kind and save it for this computer. Like `set_remote`, the choice holds
    /// for the session even when the file cannot be written; the error says so.
    pub fn set_meter(&mut self, choice: crate::meter_setting::MeterChoice) -> Result<(), String> {
        self.settings.display.meter = choice;
        let path = self
            .settings_path
            .as_deref()
            .ok_or("Settings could not be loaded; changes apply for this session only")?;
        settings::save(path, &self.settings)
    }

    /// How large the interface is drawn: what the settings file says, or 100 % where it says a size
    /// that isn't offered.
    pub fn zoom(&self) -> crate::zoom::Zoom {
        crate::zoom::Zoom::of_percent(self.settings.display.zoom).unwrap_or_default()
    }

    /// The percent the settings file holds, if it isn't one of those offered.
    pub fn zoom_not_offered(&self) -> Option<u32> {
        let percent = self.settings.display.zoom;
        crate::zoom::Zoom::of_percent(percent)
            .is_none()
            .then_some(percent)
    }

    /// Choose the zoom and save it for this computer. Like `set_meter`, the choice holds for the
    /// session even when the file cannot be written; the error says so.
    pub fn set_zoom(&mut self, zoom: crate::zoom::Zoom) -> Result<(), String> {
        self.settings.display.zoom = zoom.percent();
        let path = self
            .settings_path
            .as_deref()
            .ok_or("Settings could not be loaded; changes apply for this session only")?;
        settings::save(path, &self.settings)
    }

    /// The theme: what the settings file names, or Dark where it names one that isn't offered.
    pub fn theme(&self) -> crate::theme_setting::ThemeChoice {
        crate::theme_setting::ThemeChoice::of_name(&self.settings.display.theme).unwrap_or_default()
    }

    /// The name the settings file holds, if it isn't one of those offered.
    pub fn theme_not_offered(&self) -> Option<&str> {
        let name = &self.settings.display.theme;
        crate::theme_setting::ThemeChoice::of_name(name)
            .is_none()
            .then_some(name)
    }

    /// Choose the theme and save it for this computer. Like `set_meter`, the choice holds for the
    /// session even when the file cannot be written; the error says so.
    pub fn set_theme(&mut self, theme: crate::theme_setting::ThemeChoice) -> Result<(), String> {
        self.settings.display.theme = theme.name().into();
        let path = self
            .settings_path
            .as_deref()
            .ok_or("Settings could not be loaded; changes apply for this session only")?;
        settings::save(path, &self.settings)
    }

    /// Whether the Envelopes tab draws the clip's other envelopes behind the chosen one (the
    /// Control chooser's *Show other envelopes*; the settings file's Display section).
    pub fn show_other_envelopes(&self) -> bool {
        self.settings.display.show_other_envelopes
    }

    /// Show or hide the other envelopes and save the choice for this computer. Like `set_meter`,
    /// the choice holds for the session even when the file cannot be written; the error says so.
    pub fn set_show_other_envelopes(&mut self, show: bool) -> Result<(), String> {
        self.settings.display.show_other_envelopes = show;
        let path = self
            .settings_path
            .as_deref()
            .ok_or("Settings could not be loaded; changes apply for this session only")?;
        settings::save(path, &self.settings)
    }

    /// Whether a clip's script is lit as it plays (Highlight in the Script tab; the settings file's Display
    /// section).
    pub fn highlight_script(&self) -> bool {
        self.settings.display.highlight_script
    }

    /// Light scripts as they play, or don't, and save the choice for this computer. Like `set_meter`, the
    /// choice holds for the session even when the file cannot be written; the error says so.
    pub fn set_highlight_script(&mut self, light: bool) -> Result<(), String> {
        self.settings.display.highlight_script = light;
        let path = self
            .settings_path
            .as_deref()
            .ok_or("Settings could not be loaded; changes apply for this session only")?;
        settings::save(path, &self.settings)
    }

    /// Whether launching a clip, a group's slot or a scene also selects it (Settings, Launch).
    pub fn select_on_launch(&self) -> bool {
        self.settings.launch.select_on_launch
    }

    /// Choose whether a launch selects, and save it for this computer. Like `set_meter`, the choice
    /// holds for the session even when the file cannot be written; the error says so.
    pub fn set_select_on_launch(&mut self, select: bool) -> Result<(), String> {
        self.settings.launch.select_on_launch = select;
        let path = self
            .settings_path
            .as_deref()
            .ok_or("Settings could not be loaded; changes apply for this session only")?;
        settings::save(path, &self.settings)
    }

    /// A capture shows or hides the other envelopes without saving the choice.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn hold_other_envelopes(&mut self, show: bool) {
        self.settings.display.show_other_envelopes = show;
    }

    /// A capture draws a meter kind without saving it: the computer's own choice stays as it was.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn hold_meter(&mut self, choice: crate::meter_setting::MeterChoice) {
        self.settings.display.meter = choice;
    }

    /// Tests point the settings at a file of their own instead of the machine's.
    #[cfg(test)]
    pub(crate) fn use_settings_file(&mut self, current: PathBuf) -> Result<(), String> {
        let location = settings::Location {
            current,
            legacy: None,
        };
        self.settings = settings::load(&location)?;
        self.settings_path = Some(location.current);
        Ok(())
    }

    /// A capture draws the MIDI tab with three ports, whatever hardware is attached: Launchpad
    /// (connected, Remote off), Keys (connected, on) and Old Controller (saved on, not
    /// connected). Nothing is saved.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn hold_midi_ports(&mut self) {
        let port = |name: &str| qtable_remote::Port {
            id: name.into(),
            name: name.into(),
            remote: false,
            connected: true,
            error: None,
        };
        self.ports = PortSnapshot {
            ports: vec![port("Launchpad"), port("Keys")],
            error: None,
        };
        self.settings.midi.remote.insert("Keys".into(), true);
        self.settings
            .midi
            .remote
            .insert("Old Controller".into(), true);
        self.held_ports = true;
    }

    pub fn refresh_ports(&mut self) -> Option<String> {
        #[cfg(any(test, feature = "dev-hooks"))]
        if self.held_ports {
            return None;
        }
        let ports = self.runtime.as_ref()?.snapshot();
        let error = if ports != self.ports {
            ports
                .error
                .clone()
                .or_else(|| ports.ports.iter().find_map(|port| port.error.clone()))
        } else {
            None
        };
        self.ports = ports;
        error
    }

    pub fn observe(&mut self, drain: Drain) {
        if drain.activity != self.activity {
            self.last_activity = Some(Instant::now());
            self.activity = drain.activity;
        }
        for event in drain.events {
            if self.debug_print {
                eprintln!(
                    "MIDI input #{} {:?} {:?} {:?}",
                    event.sequence, event.received_at, event.endpoint, event.input
                );
            }
            if self.debug_log.len() == DEBUG_LOG_LIMIT {
                self.debug_log.pop_front();
            }
            self.debug_log.push_back(event);
        }
    }

    pub fn activity_level(&self) -> f32 {
        self.last_activity.map_or(0.0, |last| {
            1.0 - (last.elapsed().as_secs_f32() / ACTIVITY_DECAY.as_secs_f32()).min(1.0)
        })
    }
}
