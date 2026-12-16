mod dialogs;
mod file;
mod history;
mod recovery;
mod snapshot;
#[cfg(test)]
mod test_support;

pub use dialogs::{
    load_recording_path, pick_recording_path, pick_save_path, save_dialog, warn_identity_mismatch,
};
pub use file::{IdentityStamps, RecordingFile, RecordingMetadata};
pub use history::{HistoryEntry, HistoryEntryKind, RecordingHistory};
pub use recovery::{RecoverySessionContext, RecoveryStore, RecoveryWriter};
pub use snapshot::{PersistedSnapshot, RecordingSnapshot};

use serde::{Deserialize, Serialize};

pub const TAS_TICKS_PER_SECOND: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordingSessionKind {
    Rec,
    Continue,
}

pub fn format_recording_duration(ticks: u32) -> String {
    let total_seconds = ticks / TAS_TICKS_PER_SECOND;
    let centiseconds = ticks % TAS_TICKS_PER_SECOND;
    format!(
        "{}:{:02}.{:02}",
        total_seconds / 60,
        total_seconds % 60,
        centiseconds
    )
}

pub fn completed_session_label(
    kind: RecordingSessionKind,
    start_tick: u32,
    end_tick: u32,
) -> Option<String> {
    if end_tick <= start_tick {
        return None;
    }

    let segment_ticks = end_tick - start_tick;
    let segment = format_recording_duration(segment_ticks);

    let label = match kind {
        RecordingSessionKind::Rec => format!("Recorded {}", segment),
        RecordingSessionKind::Continue => format!(
            "Continued from {}, total {}",
            format_recording_duration(start_tick),
            format_recording_duration(end_tick)
        ),
    };
    Some(label)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinishStamp {
    pub cs: u32,
    pub exact: bool,
}

pub fn format_finish_time(cs: u32, exact: bool) -> String {
    if exact {
        format_recording_duration(cs)
    } else {
        format!("~{}", format_recording_duration(cs))
    }
}

pub fn finished_session_label(finish: FinishStamp) -> String {
    format!("Finish {}", format_finish_time(finish.cs, finish.exact))
}

pub fn geometry_race_time_cs(
    finish_tick: u32,
    start_cross_tick: Option<u32>,
    first_moving: Option<u32>,
) -> u32 {
    let start = start_cross_tick.or(first_moving).unwrap_or(0);
    finish_tick.saturating_sub(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_recording_duration_uses_clock_format() {
        assert_eq!(format_recording_duration(0), "0:00.00");
        assert_eq!(format_recording_duration(2303), "0:23.03");
        assert_eq!(format_recording_duration(5303), "0:53.03");
        assert_eq!(format_recording_duration(65536), "10:55.36");
    }

    #[test]
    fn completed_session_label_formats_rec_and_continue() {
        assert_eq!(
            completed_session_label(RecordingSessionKind::Rec, 0, 2303).as_deref(),
            Some("Recorded 0:23.03")
        );
        assert_eq!(
            completed_session_label(RecordingSessionKind::Continue, 3000, 5303).as_deref(),
            Some("Continued from 0:30.00, total 0:53.03")
        );
        assert!(
            completed_session_label(RecordingSessionKind::Rec, 100, 100).is_none(),
            "zero-length sessions should not create labels"
        );
    }

    #[test]
    fn finished_session_label_is_the_race_time() {
        let exact = |cs| FinishStamp { cs, exact: true };
        let approx = |cs| FinishStamp { cs, exact: false };
        assert_eq!(finished_session_label(exact(5334)), "Finish 0:53.34");
        assert_eq!(finished_session_label(exact(23_546)), "Finish 3:55.46");
        assert_eq!(finished_session_label(approx(23_062)), "Finish ~3:50.62");
        assert_eq!(format_finish_time(23_057, true), "3:50.57");
        assert_eq!(format_finish_time(23_062, false), "~3:50.62");
    }

    #[test]
    fn geometry_race_time_runs_from_the_start_line_not_first_movement() {
        assert_eq!(geometry_race_time_cs(23_846, Some(789), Some(288)), 23_057);
        assert_eq!(geometry_race_time_cs(23_846, None, Some(288)), 23_558);
        assert_eq!(geometry_race_time_cs(100, None, None), 100);
        assert_eq!(
            geometry_race_time_cs(50, Some(80), None),
            0,
            "never negative"
        );
    }

    #[test]
    fn format_recording_duration_boundary_values() {
        assert_eq!(format_recording_duration(0), "0:00.00");
        assert_eq!(format_recording_duration(1), "0:00.01");
        assert_eq!(format_recording_duration(99), "0:00.99");
        assert_eq!(format_recording_duration(100), "0:01.00");
        assert_eq!(format_recording_duration(5999), "0:59.99");
        assert_eq!(format_recording_duration(6000), "1:00.00");
        assert_eq!(format_recording_duration(65536), "10:55.36");
    }

    #[test]
    fn completed_session_label_zero_length_is_none() {
        assert!(completed_session_label(RecordingSessionKind::Rec, 50, 50).is_none());
        assert!(completed_session_label(RecordingSessionKind::Rec, 50, 49).is_none());
        assert!(completed_session_label(RecordingSessionKind::Continue, 100, 100).is_none());
    }

    #[test]
    fn completed_session_label_continue_shows_start_and_total() {
        let label = completed_session_label(RecordingSessionKind::Continue, 6000, 12000).unwrap();
        assert_eq!(label, "Continued from 1:00.00, total 2:00.00");
    }
}
