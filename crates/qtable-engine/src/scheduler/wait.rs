//! Coarse waits stop before the final clip/frame spin windows.
use std::time::Duration;

/// None means poll commands without sleeping. A timed wait is capped at 1 ms: macOS timer
/// slack on a longer wait can overshoot the entire spin window, even at USER_INTERACTIVE QoS.
/// Stream work has no spin window (decided 2026-12-03): its deadline only caps the wait,
/// and while it is due the wait becomes a poll.
pub(super) fn coarse(
    clip: Duration,
    frame: Option<Duration>,
    stream: Option<Duration>,
) -> Option<Duration> {
    let clip_spin = Duration::from_millis(6);
    let frame_spin = Duration::from_millis(1);
    if clip <= clip_spin
        || frame.is_some_and(|wait| wait <= frame_spin)
        || stream.is_some_and(|wait| wait.is_zero())
    {
        None
    } else {
        Some(
            (clip - clip_spin)
                .min(frame.map_or(frame_spin, |wait| wait - frame_spin))
                .min(stream.unwrap_or(Duration::MAX))
                .min(Duration::from_millis(1)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_and_frame_spin_windows_include_their_boundaries() {
        let far = Duration::from_secs(1);
        for clip in [Duration::ZERO, Duration::from_millis(6)] {
            assert_eq!(coarse(clip, None, None), None);
            assert_eq!(coarse(clip, Some(far), None), None);
        }
        for frame in [Duration::ZERO, Duration::from_millis(1)] {
            assert_eq!(coarse(far, Some(frame), None), None);
        }
        let ns = Duration::from_nanos(1);
        assert_eq!(coarse(Duration::from_millis(6) + ns, None, None), Some(ns));
        assert_eq!(
            coarse(far, Some(Duration::from_millis(1) + ns), None),
            Some(ns)
        );
    }

    #[test]
    fn coarse_wait_preserves_both_margins_and_never_exceeds_one_millisecond() {
        let far = Duration::from_secs(1);
        let ms = Duration::from_millis(1);
        assert_eq!(coarse(far, None, None), Some(ms));
        assert_eq!(coarse(far, Some(far), None), Some(ms));
        assert_eq!(
            coarse(Duration::from_micros(6_250), Some(far), None),
            Some(ms / 4)
        );
        assert_eq!(
            coarse(far, Some(Duration::from_micros(1_500)), None),
            Some(ms / 2)
        );
        assert_eq!(
            coarse(
                Duration::from_micros(6_750),
                Some(Duration::from_micros(1_250)),
                None,
            ),
            Some(ms / 4),
        );
    }

    #[test]
    fn stream_work_caps_the_wait_and_polls_while_due_but_moves_no_spin_window() {
        let far = Duration::from_secs(1);
        let ms = Duration::from_millis(1);
        assert_eq!(coarse(far, None, Some(Duration::ZERO)), None, "due: poll");
        assert_eq!(coarse(far, Some(far), Some(ms / 4)), Some(ms / 4));
        assert_eq!(
            coarse(far, None, Some(far)),
            Some(ms),
            "still capped at 1 ms"
        );
        // No spin window of its own: due in 100 us is a 100 us wait, not a poll.
        let soon = Duration::from_micros(100);
        assert_eq!(coarse(far, None, Some(soon)), Some(soon));
        // The clip and frame margins still win.
        assert_eq!(
            coarse(Duration::from_micros(6_250), None, Some(ms / 2)),
            Some(ms / 4)
        );
        assert_eq!(coarse(Duration::from_millis(6), None, Some(far)), None);
    }
}
