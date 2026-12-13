//! Lock-free per-source level measurement for routed capture (B-32).
//!
//! Only two integers per source leave the capture path: window peak and window
//! RMS as a percentage of full scale. No samples are copied or retained.
use serde::Serialize;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

/// Peak and energy of one accepted packet, computed before it is queued.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PacketLevel {
    pub(crate) peak: u32,
    pub(crate) square_sum: u64,
    pub(crate) frames: u64,
}

pub(crate) fn measure_packet(samples: &[i16]) -> PacketLevel {
    let mut peak = 0u32;
    let mut square_sum = 0u64;
    for sample in samples {
        let magnitude = i32::from(*sample).unsigned_abs();
        peak = peak.max(magnitude);
        square_sum += u64::from(magnitude) * u64::from(magnitude);
    }
    PacketLevel {
        peak,
        square_sum,
        frames: samples.len() as u64,
    }
}

/// One drained window, already scaled to whole percent of full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LevelWindow {
    pub(crate) peak_percent: u8,
    pub(crate) rms_percent: u8,
}

fn percent_of_full_scale(value: f64) -> u8 {
    (value / f64::from(i16::MAX) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8
}

pub(crate) fn window_from_totals(peak: u32, square_sum: u64, frames: u64) -> LevelWindow {
    if frames == 0 {
        return LevelWindow::default();
    }
    LevelWindow {
        peak_percent: percent_of_full_scale(f64::from(peak)),
        rms_percent: percent_of_full_scale((square_sum as f64 / frames as f64).sqrt()),
    }
}

#[derive(Default)]
struct MeterState {
    peak: AtomicU32,
    square_sum: AtomicU64,
    frames: AtomicU64,
}

/// Shared between the producer (writer) and the coordinator that drains it.
#[derive(Clone, Default)]
pub(crate) struct SourceLevelMeter(Arc<MeterState>);

impl SourceLevelMeter {
    pub(crate) fn record(&self, level: PacketLevel) {
        if level.frames == 0 {
            return;
        }
        self.0.peak.fetch_max(level.peak, Ordering::AcqRel);
        self.0
            .square_sum
            .fetch_add(level.square_sum, Ordering::AcqRel);
        self.0.frames.fetch_add(level.frames, Ordering::AcqRel);
    }

    /// Reads and clears the window. A packet recorded concurrently lands in this
    /// window or the next, never in both.
    pub(crate) fn take_window(&self) -> LevelWindow {
        let peak = self.0.peak.swap(0, Ordering::AcqRel);
        let square_sum = self.0.square_sum.swap(0, Ordering::AcqRel);
        let frames = self.0.frames.swap(0, Ordering::AcqRel);
        window_from_totals(peak, square_sum, frames)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RoutedLevelSource {
    pub(crate) source_id: String,
    pub(crate) peak_percent: u8,
    pub(crate) rms_percent: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RoutedLevelEvent {
    pub(crate) recording_id: String,
    pub(crate) sources: Vec<RoutedLevelSource>,
}

pub(crate) const LEVEL_EVENT_NAME: &str = "capture-route-level";

pub(crate) type LevelSink = Arc<dyn Fn(RoutedLevelEvent) + Send + Sync>;

pub(crate) fn level_event(
    recording_id: &str,
    meters: &[(String, SourceLevelMeter)],
) -> RoutedLevelEvent {
    RoutedLevelEvent {
        recording_id: recording_id.to_owned(),
        sources: meters
            .iter()
            .map(|(source_id, meter)| {
                let window = meter.take_window();
                RoutedLevelSource {
                    source_id: source_id.clone(),
                    peak_percent: window.peak_percent,
                    rms_percent: window.rms_percent,
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_empty_windows_report_zero() {
        let meter = SourceLevelMeter::default();
        assert_eq!(meter.take_window(), LevelWindow::default());
        meter.record(measure_packet(&[0; 480]));
        assert_eq!(meter.take_window(), LevelWindow::default());
    }

    #[test]
    fn full_scale_reports_one_hundred() {
        let meter = SourceLevelMeter::default();
        meter.record(measure_packet(&[i16::MAX; 480]));
        assert_eq!(
            meter.take_window(),
            LevelWindow {
                peak_percent: 100,
                rms_percent: 100
            }
        );
        // i16::MIN has larger magnitude than MAX and must still clamp.
        meter.record(measure_packet(&[i16::MIN; 480]));
        assert_eq!(meter.take_window().peak_percent, 100);
    }

    #[test]
    fn half_scale_and_sparse_peak_separate_peak_from_rms() {
        let meter = SourceLevelMeter::default();
        meter.record(measure_packet(&[i16::MAX / 2; 480]));
        let window = meter.take_window();
        assert_eq!((window.peak_percent, window.rms_percent), (50, 50));

        let mut sparse = vec![0i16; 99];
        sparse.push(i16::MAX);
        meter.record(measure_packet(&sparse));
        let window = meter.take_window();
        assert_eq!(window.peak_percent, 100);
        assert_eq!(window.rms_percent, 10); // sqrt(1/100)
    }

    #[test]
    fn packets_in_one_window_combine_and_take_window_resets() {
        let meter = SourceLevelMeter::default();
        meter.record(measure_packet(&[i16::MAX / 4; 100]));
        meter.record(measure_packet(&[i16::MAX / 2; 100]));
        let window = meter.take_window();
        assert_eq!(window.peak_percent, 50);
        // rms of equal-length 25 % and 50 % packets = sqrt((0.0625+0.25)/2) ≈ 0.395
        assert_eq!(window.rms_percent, 40);
        assert_eq!(meter.take_window(), LevelWindow::default());
    }

    #[test]
    fn empty_packet_is_ignored() {
        let meter = SourceLevelMeter::default();
        meter.record(measure_packet(&[]));
        assert_eq!(meter.take_window(), LevelWindow::default());
    }

    #[test]
    fn event_has_one_integer_entry_per_source_and_no_audio() {
        let loud = SourceLevelMeter::default();
        let quiet = SourceLevelMeter::default();
        loud.record(measure_packet(&[i16::MAX; 48]));
        let meters = vec![("a".to_owned(), loud), ("b".to_owned(), quiet)];
        let event = level_event("rec-1", &meters);
        assert_eq!(event.sources.len(), 2);
        assert_eq!(event.sources[0].peak_percent, 100);
        assert_eq!(event.sources[1].peak_percent, 0);
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["recordingId"], "rec-1");
        let keys: Vec<_> = json["sources"][0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys.len(), 3);
        assert!(keys.contains(&"sourceId".to_owned()));
        assert!(keys.contains(&"peakPercent".to_owned()));
        assert!(keys.contains(&"rmsPercent".to_owned()));
    }
}
