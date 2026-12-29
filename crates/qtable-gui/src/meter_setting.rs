//! The meter kind as a machine-wide choice: which kinds the Settings pane offers, how each is
//! named in the settings file, and which engine kind each one switches on. The choice is saved
//! in the machine settings file (`remote/settings.rs`, its `display` section), never in a
//! project, so changing it leaves the project clean.
use qtable_engine::meter::MeterKind;
use serde::{Deserialize, Serialize};

/// A meter kind as the settings file stores it. The variant names are the file's words, so
/// renaming one breaks files already written: Score kept the word of the raster it replaced.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MeterChoice {
    #[default]
    PeakFlow,
    AddressBands,
    RasterScope,
}

impl MeterChoice {
    /// What the engine gathers for this choice.
    pub(crate) fn kind(self) -> MeterKind {
        match self {
            Self::PeakFlow => MeterKind::PeakFlow,
            Self::AddressBands => MeterKind::AddressBands,
            Self::RasterScope => MeterKind::RasterScope,
        }
    }
}

/// One entry of the Settings pane's Meter dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Offered {
    pub choice: MeterChoice,
    pub label: &'static str,
}

impl std::fmt::Display for Offered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

/// The dropdown's entry for `choice`. The match is exhaustive, so a new kind can't be added
/// without its label.
pub(crate) const fn offered(choice: MeterChoice) -> Offered {
    Offered {
        choice,
        label: match choice {
            MeterChoice::PeakFlow => "Peak and flow",
            MeterChoice::AddressBands => "Address bands",
            MeterChoice::RasterScope => "Score",
        },
    }
}

/// The kinds in the order the dropdown lists them: all three the design names.
pub(crate) const OFFERED: &[Offered] = &[
    offered(MeterChoice::PeakFlow),
    offered(MeterChoice::AddressBands),
    offered(MeterChoice::RasterScope),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_and_flow_is_the_default_and_all_three_kinds_are_offered_in_the_designs_order() {
        assert_eq!(MeterChoice::default(), MeterChoice::PeakFlow);
        assert_eq!(MeterChoice::default().kind(), MeterKind::PeakFlow);
        assert_eq!(
            OFFERED.iter().map(|e| e.choice).collect::<Vec<_>>(),
            [
                MeterChoice::PeakFlow,
                MeterChoice::AddressBands,
                MeterChoice::RasterScope
            ]
        );
        assert_eq!(offered(MeterChoice::AddressBands).label, "Address bands");
        assert_eq!(offered(MeterChoice::RasterScope).label, "Score");
    }

    #[test]
    fn each_choice_switches_on_its_own_engine_kind() {
        assert_eq!(MeterChoice::AddressBands.kind(), MeterKind::AddressBands);
        assert_eq!(MeterChoice::RasterScope.kind(), MeterKind::RasterScope);
    }
}
