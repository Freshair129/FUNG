//! Native endpoint loopback retains packet flags that CPAL does not expose.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::live_meeting::{
    flush_capture_tail, process_capture_sample_batch_with_gap_reason, CaptureEvent, CaptureReady,
    CaptureSampleBatch, CHANNEL_MIC, CHANNEL_SYSTEM,
};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

const RATE: u64 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EndpointCaptureFlow {
    RenderLoopback,
    Capture,
}

#[derive(Clone, Copy)]
struct EndpointCaptureConfig {
    fragment_ms: u64,
    flow: EndpointCaptureFlow,
}

impl EndpointCaptureFlow {
    fn data_flow(self) -> EDataFlow {
        match self {
            Self::RenderLoopback => eRender,
            Self::Capture => eCapture,
        }
    }

    pub(crate) fn stream_flags(self) -> u32 {
        let conversion =
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        match self {
            Self::RenderLoopback => conversion | AUDCLNT_STREAMFLAGS_LOOPBACK,
            Self::Capture => conversion,
        }
    }

    fn channel(self) -> &'static str {
        match self {
            Self::RenderLoopback => CHANNEL_SYSTEM,
            Self::Capture => CHANNEL_MIC,
        }
    }

    pub(crate) fn audit_name(self) -> &'static str {
        match self {
            Self::RenderLoopback => "renderLoopback",
            Self::Capture => "capture",
        }
    }

    fn thread_name(self) -> &'static str {
        match self {
            Self::RenderLoopback => "fung-endpoint-loopback",
            Self::Capture => "fung-microphone-capture",
        }
    }

    fn discontinuity_reason(self) -> &'static str {
        match self {
            Self::RenderLoopback => "system_loopback_discontinuity",
            Self::Capture => "microphone_capture_discontinuity",
        }
    }
}

use crate::endpoint_packet_sink::{EndpointPacketProducer, PacketStamp, SinkFault};
fn validate_sink_selection(
    selection: &EndpointSelection,
    sink: &Option<EndpointPacketProducer>,
) -> Result<(), String> {
    if let Some(sink) = sink {
        if *selection != EndpointSelection::ExactId(sink.scope().endpoint_id().to_owned()) {
            return Err("source packet sink must use its own explicitly bound endpoint ID".into());
        }
    }
    Ok(())
}
// Structural validation only. A matching scope never creates a prepared ticket.
fn validate_capture_entry_shape(
    selection: &EndpointSelection,
    sink: &Option<EndpointPacketProducer>,
    ticket_scope: Option<&crate::endpoint_packet_sink::SourcePacketScope>,
) -> Result<(), String> {
    validate_sink_selection(selection, sink)?;
    match (sink.as_ref(), ticket_scope) {
        (None, None) => Ok(()),
        (Some(sink), Some(scope)) if sink.scope() == scope => Ok(()),
        (Some(_), None) => Err("raw source sink requires a prepared native factory ticket".into()),
        _ => Err("native ticket/sink scope mismatch".into()),
    }
}
struct NativePacketObservation {
    index: u64,
    qpc: u64,
    observed_now_hns: u64,
    flags: u32,
}
/// The native worker's stream failure text for a sink fault. Routed capture
/// reuses it to attribute a guard rejection to the fault that stopped the stream.
pub(crate) fn packet_sink_failure(fault: &SinkFault) -> String {
    format!("source packet sink failed: {fault:?}")
}
fn dispatch_endpoint_packet(
    packet_sink: &mut Option<EndpointPacketProducer>,
    batch: CaptureSampleBatch,
    observation: NativePacketObservation,
    legacy: impl FnOnce(CaptureSampleBatch),
) -> Result<(), String> {
    if let Some(sink) = packet_sink.as_mut() {
        sink.push_native(
            PacketStamp {
                first_sample: batch.first_sample,
                silence_before: batch.silence_before,
                native_index: observation.index,
                native_qpc_hns: observation.qpc,
                observed_qpc_hns: observation.observed_now_hns,
                native_flags: observation.flags,
            },
            batch.samples,
        )
        .map_err(|fault| packet_sink_failure(&fault))
    } else {
        legacy(batch);
        Ok(())
    }
}
#[cfg(test)]
mod packet_seam_tests {
    use super::*;
    use crate::endpoint_packet_sink::{packet_channel, FrameSpan, SinkRead, SourcePacketScope};
    #[test]
    fn raw_sink_without_factory_ticket_is_rejected_before_native_work() {
        let scope =
            SourcePacketScope::new(uuid::Uuid::new_v4(), 1, "opaque-A".into(), 48000, 1).unwrap();
        let (producer, _receiver) = packet_channel(scope.clone(), 1).unwrap();
        let sink = Some(producer);
        let selected = EndpointSelection::ExactId("opaque-A".into());
        assert!(validate_capture_entry_shape(&selected, &sink, None).is_err());
        // This checks input shape only and cannot mint or run a native ticket.
        assert!(validate_capture_entry_shape(&selected, &sink, Some(&scope)).is_ok());
        let wrong_epoch =
            SourcePacketScope::new(scope.source_id(), 2, "opaque-A".into(), 48000, 1).unwrap();
        assert!(validate_capture_entry_shape(&selected, &sink, Some(&wrong_epoch)).is_err());
        assert!(validate_capture_entry_shape(&selected, &None, Some(&scope)).is_err());
        assert!(validate_capture_entry_shape(
            &EndpointSelection::LegacyFriendlyName("Speakers".into()),
            &None,
            None
        )
        .is_ok());
    }
    #[test]
    fn source_sink_requires_its_own_explicit_endpoint_before_native_activation() {
        let scope =
            SourcePacketScope::new(uuid::Uuid::new_v4(), 1, "opaque-A".into(), 48000, 1).unwrap();
        let (producer, _receiver) = packet_channel(scope, 1).unwrap();
        let sink = Some(producer);
        assert!(validate_sink_selection(
            &EndpointSelection::LegacyFriendlyName("Speakers".into()),
            &sink
        )
        .is_err());
        assert!(
            validate_sink_selection(&EndpointSelection::ExactId("opaque-B".into()), &sink).is_err()
        );
        assert!(
            validate_sink_selection(&EndpointSelection::ExactId("opaque-A".into()), &sink).is_ok()
        );
        assert!(validate_sink_selection(
            &EndpointSelection::LegacyFriendlyName("Speakers".into()),
            &None
        )
        .is_ok());
    }
    #[test]
    fn raw_source_sink_retains_one_frame_tail_and_native_flags_off_legacy_writer() {
        const N: u64 = 10_000_000;
        const B: u64 = N + 10_000;
        let scope =
            SourcePacketScope::new(uuid::Uuid::new_v4(), 1, "opaque".into(), 48000, B).unwrap();
        let (mut producer, mut receiver) = packet_channel(scope, 2).unwrap();
        producer.bind_native_clock(N, 48000).unwrap();
        producer.confirm_native_ready(N + 1000).unwrap();
        producer
            .push_native(
                PacketStamp {
                    first_sample: 0,
                    silence_before: None,
                    native_index: 1,
                    native_qpc_hns: N,
                    observed_qpc_hns: B - 1,
                    native_flags: 0,
                },
                vec![9; 48],
            )
            .unwrap();
        let mut sink = Some(producer);
        dispatch_endpoint_packet(
            &mut sink,
            CaptureSampleBatch {
                first_sample: 48,
                samples: vec![0],
                silence_before: None,
            },
            NativePacketObservation {
                index: 777,
                qpc: B,
                observed_now_hns: B + 1,
                flags: 2,
            },
            |_| panic!("source packets must not enter legacy disk writer"),
        )
        .unwrap();
        sink.take().unwrap().finish(Ok(()));
        let SinkRead::Packet(packet) = receiver.recv_timeout(Duration::ZERO).unwrap() else {
            panic!()
        };
        assert_eq!(packet.frames, FrameSpan { start: 0, end: 1 });
        assert_eq!(packet.samples, vec![0]);
        assert_eq!(packet.native_stamp.native_flags, 2);
        assert_eq!(packet.native_stamp.native_index, 777);
        assert_eq!(packet.native_stamp.native_qpc_hns, B);
        assert_eq!(packet.native_stamp.observed_qpc_hns, B + 1);
    }
    #[test]
    fn no_source_sink_keeps_existing_legacy_batch_and_idle_metadata() {
        let mut called = false;
        dispatch_endpoint_packet(
            &mut None,
            CaptureSampleBatch {
                first_sample: 960,
                samples: vec![9; 480],
                silence_before: Some(480),
            },
            NativePacketObservation {
                index: 7,
                qpc: 8,
                observed_now_hns: 9,
                flags: 0,
            },
            |batch| {
                called = true;
                assert_eq!(batch.first_sample, 960);
                assert_eq!(batch.samples, vec![9; 480]);
                assert_eq!(batch.silence_before, Some(480));
            },
        )
        .unwrap();
        assert!(called);
    }
}

/// A legacy display-name choice is deliberately distinct from a native opaque ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EndpointSelection {
    LegacyFriendlyName(String),
    ExactId(String),
}

fn resolve_endpoint_id(
    selection: &EndpointSelection,
    legacy_matches: impl FnOnce(&str) -> Result<Vec<String>, String>,
    exact_lookup: impl FnOnce(&str) -> Result<String, String>,
) -> Result<String, String> {
    match selection {
        EndpointSelection::LegacyFriendlyName(name) => {
            let ids = legacy_matches(name)?;
            if ids.len() != 1 {
                return Err(
                    "selected system audio endpoint is absent or its name is ambiguous".into(),
                );
            }
            Ok(ids[0].clone())
        }
        EndpointSelection::ExactId(id) => {
            if id.is_empty() || id.len() > 4096 || id.contains('\0') {
                return Err("invalid opaque audio endpoint ID".into());
            }
            let observed = exact_lookup(id)?;
            if observed != *id {
                return Err("native endpoint identity changed during lookup".into());
            }
            Ok(observed)
        }
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;
    #[test]
    fn legacy_duplicate_name_still_fails_and_never_uses_default() {
        let result = resolve_endpoint_id(
            &EndpointSelection::LegacyFriendlyName("Speakers".into()),
            |_| Ok(vec!["id-A".into(), "id-B".into()]),
            |_| panic!("no exact fallback"),
        );
        assert!(result.is_err());
    }
    #[test]
    fn exact_id_bypasses_duplicate_or_broken_friendly_name_inventory() {
        let result = resolve_endpoint_id(
            &EndpointSelection::ExactId("opaque-A".into()),
            |_| panic!("opaque selection must not enumerate/match names"),
            |id| Ok(id.into()),
        );
        assert_eq!(result.unwrap(), "opaque-A");
    }
    #[test]
    fn exact_missing_id_never_falls_back_to_a_name_or_default() {
        let result = resolve_endpoint_id(
            &EndpointSelection::ExactId("missing".into()),
            |_| panic!("no name fallback"),
            |_| Err("native GetDevice: absent".into()),
        );
        assert_eq!(result.unwrap_err(), "native GetDevice: absent");
    }
    #[test]
    fn exact_alias_roundtrip_mismatch_is_not_silently_accepted() {
        let result = resolve_endpoint_id(
            &EndpointSelection::ExactId("opaque-A".into()),
            |_| panic!("no enumeration"),
            |_| Ok("opaque-B".into()),
        );
        assert!(result.unwrap_err().contains("identity"));
    }
    #[test]
    fn exact_invalid_ids_are_rejected_before_native_lookup() {
        for id in ["".into(), "bad\0id".into(), "x".repeat(4097)] {
            assert!(resolve_endpoint_id(
                &EndpointSelection::ExactId(id),
                |_| Ok(vec!["wrong".into()]),
                |_| panic!("invalid input must not reach native lookup")
            )
            .is_err());
        }
    }
    #[test]
    fn legacy_unique_friendly_name_preserves_existing_selection() {
        let result = resolve_endpoint_id(
            &EndpointSelection::LegacyFriendlyName("Speakers".into()),
            |name| {
                assert_eq!(name, "Speakers");
                Ok(vec!["old-ID".into()])
            },
            |_| panic!("legacy selection must retain old unique-name behavior"),
        );
        assert_eq!(result.unwrap(), "old-ID");
    }
}

struct PacketClock {
    admission_origin_hns: u64,
    frame_base_hns: u64,
    strict_frame_base: bool,
    end: u64,
    last_index: Option<u64>,
    last_timestamp: Option<u64>,
    previous_frames: u64,
    max_future_hns: u64,
    startup_buffer_hns: u64,
    latest_empty_hns: u64,
}

impl PacketClock {
    fn new(origin_hns: u64, max_future_hns: u64, startup_buffer_hns: u64) -> Self {
        Self {
            admission_origin_hns: origin_hns,
            frame_base_hns: origin_hns,
            strict_frame_base: false,
            end: 0,
            last_index: None,
            last_timestamp: None,
            previous_frames: 0,
            max_future_hns,
            startup_buffer_hns,
            latest_empty_hns: origin_hns,
        }
    }
    fn use_routed_frame_base(&mut self, frame_base_hns: u64) -> Result<(), String> {
        if frame_base_hns == 0 || frame_base_hns > self.admission_origin_hns {
            return Err("routed native frame base is outside the QPC range".into());
        }
        self.frame_base_hns = frame_base_hns;
        self.strict_frame_base = true;
        Ok(())
    }
    fn observe_empty(&mut self, before_query_hns: u64) -> Result<(), String> {
        if before_query_hns < self.latest_empty_hns {
            return Err("system loopback observation clock went backwards".into());
        }
        if self.last_timestamp.is_none() {
            self.latest_empty_hns = before_query_hns;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn position(
        &mut self,
        timestamp: u64,
        now: u64,
        index: u64,
        frames: u64,
        discontinuity: bool,
        timestamp_error: bool,
    ) -> Result<(u64, Option<u64>), String> {
        if timestamp_error {
            return Err("system loopback packet has TIMESTAMP_ERROR".into());
        }
        if frames > RATE * 2 {
            return Err("system loopback packet exceeds bounded size".into());
        }
        if timestamp > now.saturating_add(self.max_future_hns) {
            return Err("system loopback packet exceeds endpoint clock latency bound".into());
        }
        if timestamp < self.admission_origin_hns
            && self.admission_origin_hns - timestamp > self.max_future_hns
        {
            return Err("system loopback packet predates stream start".into());
        }
        if self.last_index.is_some_and(|last| index < last) {
            return Err("system loopback device position went backwards".into());
        }
        let to_frames = |hns: u64| -> Result<u64, String> {
            u64::try_from((u128::from(hns) * u128::from(RATE) + 5_000_000) / 10_000_000)
                .map_err(|_| "system loopback timestamp exceeded frame range".into())
        };
        let first_packet = self.last_timestamp.is_none();
        let since_empty = now
            .checked_sub(self.latest_empty_hns)
            .ok_or("system loopback observation clock went backwards")?;
        let startup_packet = first_packet && since_empty <= self.startup_buffer_hns;
        let first = if let Some(previous) = self.last_timestamp {
            let delta = timestamp
                .checked_sub(previous)
                .filter(|delta| *delta > 0)
                .ok_or("system loopback timestamp went backwards")?;
            let packet_duration = self.previous_frames * 10_000_000 / RATE;
            let idle = delta.saturating_sub(packet_duration);
            // Keep continuous audio on its sample clock. Per-packet clock
            // rounding/jitter must not accumulate into fabricated gaps or loss.
            let idle_frames = if idle > 20_000 { to_frames(idle)? } else { 0 };
            self.end
                .checked_add(idle_frames)
                .ok_or("system loopback frame range overflow")?
        } else {
            let offset_hns = if self.strict_frame_base {
                timestamp
                    .checked_sub(self.frame_base_hns)
                    .ok_or("system loopback packet timestamp predates routed frame base")?
            } else {
                timestamp.saturating_sub(self.frame_base_hns)
            };
            to_frames(offset_hns)?
        };
        if discontinuity && !startup_packet && first == self.end {
            return Err("system loopback lost audio with unknown duration".into());
        }
        // Loopback may attach to an already-running renderer, so its first
        // native position need not be zero. A first flag is a startup marker
        // only while recent empty-buffer/start observation rules out starvation.
        let silence = (first > self.end && (!discontinuity || startup_packet)).then_some(self.end);
        self.last_timestamp = Some(timestamp);
        self.previous_frames = frames;
        self.end = first
            .checked_add(frames)
            .ok_or("system loopback frame range overflow")?;
        // Native packet positions must remain monotonic.
        self.last_index = Some(index);
        Ok((first, silence))
    }
}

fn win<T>(result: windows::core::Result<T>) -> Result<T, String> {
    result.map_err(|error| format!("Windows system audio: {error}"))
}

fn qpc_hns(frequency: i64) -> Result<u64, String> {
    let mut counter = 0;
    win(unsafe { QueryPerformanceCounter(&mut counter) })?;
    if counter < 0 || frequency <= 0 {
        return Err("invalid Windows capture clock".into());
    }
    u64::try_from(counter as u128 * 10_000_000 / frequency as u128)
        .map_err(|_| "Windows capture clock overflow".into())
}

// All native references stay on this MTA. The diagnostic owner also holds the
// fresh private GUID and directly client-bound Control2, and is !Send/!Sync.
struct RunningClient {
    client: IAudioClient,
    packets: IAudioCaptureClient,
    audit: Option<crate::native_capture_session_audit::NativeCaptureSessionAudit>,
    _device: IMMDevice,
    ticket: Option<crate::native_capture_group::PreparedCapture>,
}
impl RunningClient {
    fn stop(&self) -> Result<(), String> {
        if let Some(ticket) = &self.ticket {
            ticket.revoke();
        }
        win(unsafe { self.client.Stop() })
    }
}
impl Drop for RunningClient {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

struct ComApartment;
impl Drop for ComApartment {
    fn drop(&mut self) {
        wasapi::deinitialize();
    }
}

pub(crate) fn spawn_system_capture_thread(
    name: String,
    stop: Arc<AtomicBool>,
    tx: mpsc::SyncSender<CaptureEvent>,
    root: PathBuf,
    fragment_ms: u64,
) -> Result<CaptureReady, String> {
    spawn_selected_endpoint_capture_thread(
        EndpointSelection::LegacyFriendlyName(name),
        stop,
        tx,
        root,
        fragment_ms,
        None,
    )
    .map(|ready| CaptureReady {
        device_name: ready.device_name,
    })
}

/// Shared reader entry point. Exact selection never enumerates display names or
/// follows a current default. A routed caller must provide a source-private root.
pub(crate) fn spawn_selected_endpoint_capture_thread(
    selection: EndpointSelection,
    stop: Arc<AtomicBool>,
    tx: mpsc::SyncSender<CaptureEvent>,
    root: PathBuf,
    fragment_ms: u64,
    packet_sink: Option<EndpointPacketProducer>,
) -> Result<CaptureReady, String> {
    spawn_endpoint_capture_thread(
        selection,
        stop,
        tx,
        root,
        EndpointCaptureConfig {
            fragment_ms,
            flow: EndpointCaptureFlow::RenderLoopback,
        },
        packet_sink,
        None,
    )
}

pub(crate) fn spawn_owned_endpoint_capture_thread(
    stop: Arc<AtomicBool>,
    tx: mpsc::SyncSender<CaptureEvent>,
    root: PathBuf,
    fragment_ms: u64,
    flow: EndpointCaptureFlow,
    producer: EndpointPacketProducer,
    ticket: crate::native_capture_group::PreparedCapture,
) -> Result<CaptureReady, String> {
    if producer.scope() != ticket.scope() {
        return Err("native ticket/sink scope mismatch".into());
    }
    if ticket.flow() != flow {
        return Err("native ticket/capture flow mismatch".into());
    }
    let selection = EndpointSelection::ExactId(ticket.scope().endpoint_id().to_owned());
    spawn_endpoint_capture_thread(
        selection,
        stop,
        tx,
        root,
        EndpointCaptureConfig { fragment_ms, flow },
        Some(producer),
        Some(ticket),
    )
}

fn spawn_endpoint_capture_thread(
    selection: EndpointSelection,
    stop: Arc<AtomicBool>,
    tx: mpsc::SyncSender<CaptureEvent>,
    root: PathBuf,
    config: EndpointCaptureConfig,
    packet_sink: Option<EndpointPacketProducer>,
    ticket: Option<crate::native_capture_group::PreparedCapture>,
) -> Result<CaptureReady, String> {
    validate_capture_entry_shape(
        &selection,
        &packet_sink,
        ticket.as_ref().map(|ticket| ticket.scope()),
    )?;
    if config.fragment_ms == 0 || config.fragment_ms > 60_000 {
        return Err("endpoint fragment duration outside supported bounds".into());
    }
    let (ready_tx, ready_rx) = mpsc::channel();
    let timeout_stop = stop.clone();
    std::thread::Builder::new()
        .name(config.flow.thread_name().into())
        .spawn(move || {
            let mut readiness = Some(ready_tx);
            let result = capture_selected(
                &selection,
                &stop,
                &tx,
                &root,
                config.fragment_ms,
                config.flow,
                &mut readiness,
                packet_sink,
                ticket,
            );
            if let Some(ready) = readiness {
                let _ = ready.send(Err(result
                    .err()
                    .unwrap_or_else(|| "endpoint capture stopped before start".into())));
            } else if let Err(error) = result {
                let _ = tx.send(CaptureEvent::StreamFailed {
                    channel: config.flow.channel(),
                    error,
                    terminal: true,
                });
            }
        })
        .map_err(|error| format!("start endpoint capture thread: {error}"))?;
    ready_rx
        .recv_timeout(Duration::from_secs(10))
        .map_err(|error| {
            timeout_stop.store(true, Ordering::SeqCst);
            format!("endpoint capture readiness: {error}")
        })?
}

#[allow(clippy::too_many_arguments)]
fn capture_selected(
    selection: &EndpointSelection,
    stop: &AtomicBool,
    tx: &mpsc::SyncSender<CaptureEvent>,
    root: &std::path::Path,
    fragment_ms: u64,
    flow: EndpointCaptureFlow,
    readiness: &mut Option<mpsc::Sender<Result<CaptureReady, String>>>,
    mut packet_sink: Option<EndpointPacketProducer>,
    ticket: Option<crate::native_capture_group::PreparedCapture>,
) -> Result<(), String> {
    let result = capture_selected_inner(
        selection,
        stop,
        tx,
        root,
        fragment_ms,
        flow,
        readiness,
        &mut packet_sink,
        ticket,
    );
    // The inner reader's native client has stopped/dropped before closing this
    // private queue. On any early setup or packet error preserve its real reason.
    if let Some(sink) = packet_sink {
        sink.finish(result.clone());
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn capture_selected_inner(
    selection: &EndpointSelection,
    stop: &AtomicBool,
    tx: &mpsc::SyncSender<CaptureEvent>,
    root: &std::path::Path,
    fragment_ms: u64,
    flow: EndpointCaptureFlow,
    readiness: &mut Option<mpsc::Sender<Result<CaptureReady, String>>>,
    packet_sink: &mut Option<EndpointPacketProducer>,
    ticket: Option<crate::native_capture_group::PreparedCapture>,
) -> Result<(), String> {
    validate_capture_entry_shape(
        selection,
        packet_sink,
        ticket.as_ref().map(|ticket| ticket.scope()),
    )?;
    if ticket.is_some() && stop.load(Ordering::SeqCst) {
        return Err("native group cancelled before native setup".into());
    }
    wasapi::initialize_mta()
        .ok()
        .map_err(|error| error.to_string())?;
    let _apartment = ComApartment;
    if let Some(ticket) = &ticket {
        ticket.before_start(
            packet_sink
                .as_ref()
                .ok_or("owned native sink missing")?
                .scope(),
        )?;
    }
    let enumerator: IMMDeviceEnumerator =
        win(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })?;
    let endpoint_id = resolve_endpoint_id(
        selection,
        |name| {
            // Preserve the legacy unique-friendly-name behavior, including errors.
            let direction = match flow {
                EndpointCaptureFlow::RenderLoopback => wasapi::Direction::Render,
                EndpointCaptureFlow::Capture => wasapi::Direction::Capture,
            };
            let collection = wasapi::DeviceEnumerator::new()
                .map_err(|e| e.to_string())?
                .get_device_collection(&direction)
                .map_err(|e| e.to_string())?;
            let mut ids = Vec::new();
            for index in 0..collection.get_nbr_devices().map_err(|e| e.to_string())? {
                let device = collection
                    .get_device_at_index(index)
                    .map_err(|e| e.to_string())?;
                if device.get_friendlyname().map_err(|e| e.to_string())? == name {
                    ids.push(device.get_id().map_err(|e| e.to_string())?);
                }
            }
            Ok(ids)
        },
        |id| {
            let id: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
            let device = win(unsafe { enumerator.GetDevice(PCWSTR(id.as_ptr())) })?;
            wasapi::Device::from_immdevice(device)
                .map_err(|e| e.to_string())?
                .get_id()
                .map_err(|e| e.to_string())
        },
    )?;
    let id: Vec<u16> = endpoint_id.encode_utf16().chain(Some(0)).collect();
    let device = win(unsafe { enumerator.GetDevice(PCWSTR(id.as_ptr())) })?;
    if win(unsafe { device.GetState() })? != DEVICE_STATE_ACTIVE {
        return Err("selected endpoint is not active".into());
    }
    let native_flow: IMMEndpoint = win(device.cast())?;
    if win(unsafe { native_flow.GetDataFlow() })? != flow.data_flow() {
        return Err(match flow {
            EndpointCaptureFlow::RenderLoopback => {
                "selected endpoint is not a render device".into()
            }
            EndpointCaptureFlow::Capture => "selected endpoint is not a capture device".into(),
        });
    }
    let wrapper = wasapi::Device::from_immdevice(device.clone()).map_err(|e| e.to_string())?;
    if wrapper.get_id().map_err(|e| e.to_string())? != endpoint_id {
        return Err("selected endpoint identity changed".into());
    }
    let device_name = wrapper.get_friendlyname().map_err(|e| e.to_string())?;
    let client: IAudioClient = win(unsafe { device.Activate(CLSCTX_ALL, None) })?;
    let format = WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 2,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: RATE as u32 * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let stream_flags = flow.stream_flags();
    let session_audit = if let Some(sink) = packet_sink.as_ref() {
        let audit = crate::native_capture_session_audit::NativeCaptureSessionAudit::initialize(
            &client,
            &device,
            sink.scope(),
            flow,
            &format,
            stream_flags,
            20_000_000,
        )?;
        sink.record_capture_session_audit(audit.receipt()?)?;
        Some(audit)
    } else {
        win(unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                stream_flags,
                20_000_000,
                0,
                &format,
                None,
            )
        })?;
        None
    };
    let packets: IAudioCaptureClient = win(unsafe { client.GetService() })?;
    let latency_hns = win(unsafe { client.GetStreamLatency() })?.max(0) as u64;
    let buffer_frames = win(unsafe { client.GetBufferSize() })?;
    let buffer_duration_hns = u64::from(buffer_frames) * 10_000_000 / RATE;
    if buffer_duration_hns == 0 {
        return Err(match flow {
            EndpointCaptureFlow::RenderLoopback => {
                "system loopback reported zero buffer capacity".into()
            }
            EndpointCaptureFlow::Capture => {
                "microphone capture reported zero buffer capacity".into()
            }
        });
    }
    let max_future_hns = latency_hns.max(buffer_duration_hns);
    let mut frequency = 0;
    win(unsafe { QueryPerformanceFrequency(&mut frequency) })?;
    let origin_hns = qpc_hns(frequency)?;
    let routed_clock = packet_sink.is_some();
    let frame_base_hns = if routed_clock {
        origin_hns
            .checked_sub(max_future_hns)
            .filter(|base| *base > 0)
            .ok_or("routed native frame base underflowed or reached zero")?
    } else {
        origin_hns
    };
    if let Some(sink) = packet_sink.as_mut() {
        sink.set_native_ready_origin(origin_hns)
            .map_err(|fault| format!("source packet readiness origin failed: {fault:?}"))?;
        sink.bind_native_clock(frame_base_hns, RATE as u32)
            .map_err(|fault| format!("source packet clock binding failed: {fault:?}"))?;
    }
    if ticket.is_some() && stop.load(Ordering::SeqCst) {
        return Err("native group cancelled before Start".into());
    }
    if let Some(ticket) = &ticket {
        ticket.ensure_starting()?;
    }
    win(unsafe { client.Start() })?;
    let mut running = RunningClient {
        client,
        packets,
        audit: session_audit,
        _device: device,
        ticket,
    };
    if running.ticket.is_some() && stop.load(Ordering::SeqCst) {
        return Err("native group cancelled after Start".into());
    }
    if let (Some(audit), Some(sink)) = (running.audit.as_mut(), packet_sink.as_ref()) {
        audit.observe_after_start(&running.client);
        sink.record_capture_session_audit(audit.receipt()?)?;
    }
    if let Some(ticket) = &running.ticket {
        if stop.load(Ordering::SeqCst) {
            return Err("native group cancelled before owner registration".into());
        }
        let proof = running
            .audit
            .as_ref()
            .ok_or("owned direct native audit missing")?
            .verify_live(&running.client)?;
        ticket.activate(proof)?;
        let remaining = ticket
            .scope()
            .common_origin_hns()
            .checked_sub(qpc_hns(frequency)?)
            .filter(|v| *v > 0)
            .ok_or("native group missed original common origin")?;
        ticket.wait_ready(Duration::from_nanos(remaining.saturating_mul(100)))?;
        if stop.load(Ordering::SeqCst) {
            return Err("native group cancelled before readiness".into());
        }
    }
    if let Some(sink) = packet_sink.as_mut() {
        sink.confirm_native_ready(qpc_hns(frequency)?)
            .map_err(|fault| format!("source missed native-ready deadline: {fault:?}"))?;
    }
    if let Some(ready) = readiness.take() {
        let _ = ready.send(Ok(CaptureReady { device_name }));
    }
    let mut clock = PacketClock::new(origin_hns, max_future_hns, buffer_duration_hns);
    if routed_clock {
        clock.use_routed_frame_base(frame_base_hns)?;
    }
    let mut samples = Vec::new();
    let mut timeline = 0;
    let mut expected = 0;
    let mut sequence = 0;
    let mut level = Instant::now();
    let samples_per_chunk = (RATE * fragment_ms / 1000) as usize;
    let result = (|| -> Result<(), String> {
        loop {
            let stopping = stop.load(Ordering::SeqCst);
            if stopping {
                running.stop()?;
            }
            loop {
                // Timestamp before querying: preemption after the API returns
                // must not make an old empty observation look artificially fresh.
                let before_query_hns = qpc_hns(frequency)?;
                if win(unsafe { running.packets.GetNextPacketSize() })? == 0 {
                    clock.observe_empty(before_query_hns)?;
                    break;
                }
                let mut ptr = std::ptr::null_mut();
                let (mut frames, mut flags, mut index, mut timestamp) = (0, 0, 0, 0);
                win(unsafe {
                    running.packets.GetBuffer(
                        &mut ptr,
                        &mut frames,
                        &mut flags,
                        Some(&mut index),
                        Some(&mut timestamp),
                    )
                })?;
                // Always release the native packet before disk/queue work.
                let mono = if frames as u64 > RATE * 2 {
                    Err("system loopback packet exceeds bounded buffer".to_string())
                } else if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    Ok(vec![0; frames as usize])
                } else if ptr.is_null() && frames > 0 {
                    Err("system loopback returned a null non-silent buffer".to_string())
                } else if frames == 0 {
                    Ok(Vec::new())
                } else {
                    let bytes = unsafe { std::slice::from_raw_parts(ptr, frames as usize * 4) };
                    Ok(bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|frame| {
                            let left = i16::from_le_bytes([frame[0], frame[1]]) as i32;
                            let right = i16::from_le_bytes([frame[2], frame[3]]) as i32;
                            ((left + right) / 2) as i16
                        })
                        .collect())
                };
                win(unsafe { running.packets.ReleaseBuffer(frames) })?;
                let mono = mono?;
                if frames == 0 {
                    continue;
                }
                let observed_now_hns = qpc_hns(frequency)?;
                if clock.last_index.is_none() {
                    crate::logging::log_line!("SYSTEM_FIRST_PACKET timestamp={timestamp} now={observed_now_hns} origin={origin_hns} index={index} frames={frames} flags={flags:#x} latency_hns={latency_hns} buffer_frames={buffer_frames} last_empty_hns={} startup_buffer_hns={buffer_duration_hns}", clock.latest_empty_hns);
                }
                let (first_sample, silence_before) = clock.position(
                    timestamp,
                    observed_now_hns,
                    index,
                    u64::from(frames),
                    flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0,
                    flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0,
                ).map_err(|error| format!("{error}; timestamp={timestamp} now={observed_now_hns} origin={origin_hns} index={index} frames={frames} flags={flags:#x} latency_hns={latency_hns} buffer_frames={buffer_frames} last_empty_hns={} startup_buffer_hns={buffer_duration_hns}", clock.latest_empty_hns))?;
                dispatch_endpoint_packet(
                    packet_sink,
                    CaptureSampleBatch {
                        first_sample,
                        samples: mono,
                        silence_before,
                    },
                    NativePacketObservation {
                        index,
                        qpc: timestamp,
                        observed_now_hns,
                        flags,
                    },
                    |batch| {
                        process_capture_sample_batch_with_gap_reason(
                            batch,
                            flow.channel(),
                            RATE as u32,
                            samples_per_chunk,
                            root,
                            tx,
                            &mut samples,
                            &mut timeline,
                            &mut expected,
                            &mut sequence,
                            &mut level,
                            flow.discontinuity_reason(),
                        )
                    },
                )?;
            }
            if stopping {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    })();
    // Preserve legacy tails exactly as before. Source PCM packets have already
    // transferred ownership into the bounded sink, including a one-frame tail.
    if packet_sink.is_none() {
        flush_capture_tail(
            flow.channel(),
            RATE as u32,
            root,
            tx,
            &mut samples,
            &mut timeline,
            &mut sequence,
        );
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn microphone_and_loopback_stream_flags_preserve_flow() {
        use super::*;
        let capture = EndpointCaptureFlow::Capture.stream_flags();
        let render = EndpointCaptureFlow::RenderLoopback.stream_flags();
        assert_eq!(capture & AUDCLNT_STREAMFLAGS_LOOPBACK, 0);
        assert_eq!(
            render,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
        );
    }

    use super::*;

    #[test]
    fn native_already_playing_engine_establishes_arbitrary_first_index_baseline() {
        let mut clock = PacketClock::new(3_564_052_695_895, 20_000_000, 20_000_000);
        // Actual active-engine positive control: the renderer predates this capture client.
        assert_eq!(
            clock
                .position(
                    3_564_053_142_311,
                    3_564_052_806_721,
                    4_137_600,
                    480,
                    true,
                    false
                )
                .unwrap(),
            (2143, Some(0))
        );
    }

    fn routed_test_clock() -> PacketClock {
        let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
        clock.use_routed_frame_base(980_000_000).unwrap();
        clock
    }

    #[test]
    fn legacy_pre_origin_packet_still_clamps_to_frame_zero() {
        let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
        assert_eq!(
            clock
                .position(995_000_000, 1_000_000_000, 0, 480, false, false)
                .unwrap(),
            (0, None)
        );
    }

    #[test]
    fn routed_first_packet_uses_base_and_preserves_admission_bound() {
        for (timestamp, expected) in [
            (995_000_000, 72_000),
            (1_000_000_000, 96_000),
            (980_000_000, 0),
        ] {
            let mut clock = routed_test_clock();
            let (first, _) = clock
                .position(timestamp, 1_000_000_000, 0, 480, false, false)
                .unwrap();
            assert_eq!(first, expected);
        }
        let error = routed_test_clock()
            .position(979_999_999, 1_000_000_000, 0, 480, false, false)
            .unwrap_err();
        assert!(error.contains("predates stream start"));
    }

    #[test]
    fn routed_continuous_packet_adds_no_gap_or_idle() {
        let mut clock = routed_test_clock();
        let first = clock
            .position(995_000_000, 1_000_000_000, 0, 480, false, false)
            .unwrap();
        let next = clock
            .position(995_100_010, 1_000_100_000, 480, 480, false, false)
            .unwrap();
        assert_eq!(first.0, 72_000);
        assert_eq!(next, (first.0 + 480, None));
    }

    #[test]
    fn routed_frame_base_must_be_nonzero_and_not_after_origin() {
        for base in [0, 1_000_000_001] {
            let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
            assert!(clock.use_routed_frame_base(base).is_err());
        }
    }

    #[test]
    fn native_starved_initial_buffer_keeps_loss_evidence_even_at_index_zero() {
        let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
        let (first_sample, silence_before) = clock
            .position(1_030_000_000, 1_030_100_000, 0, 480, true, false)
            .unwrap();
        assert_eq!((first_sample, silence_before), (144_000, None));
        let root = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::sync_channel(8);
        let mut samples = Vec::new();
        let (mut timeline, mut expected, mut sequence) = (0, 0, 0);
        let mut level = Instant::now();
        process_capture_sample_batch_with_gap_reason(
            CaptureSampleBatch {
                first_sample,
                samples: vec![123; 480],
                silence_before,
            },
            CHANNEL_SYSTEM,
            RATE as u32,
            480,
            root.path(),
            &tx,
            &mut samples,
            &mut timeline,
            &mut expected,
            &mut sequence,
            &mut level,
            "system_loopback_discontinuity",
        );
        assert!(matches!(
            rx.recv().unwrap(),
            CaptureEvent::SourceGap {
                start_ms: 0,
                end_ms: 3000,
                reason: "system_loopback_discontinuity",
                ..
            }
        ));
        assert!(
            matches!(rx.recv().unwrap(), CaptureEvent::Chunk(chunk) if (chunk.start_ms, chunk.end_ms)==(3000,3010))
        );
    }

    #[test]
    fn native_contiguous_packets_ignore_nominal_qpc_drift() {
        for interval in [99_990, 100_010] {
            let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
            for packet in 0..1000 {
                let timestamp = 1_000_000_000 + packet * interval;
                assert_eq!(
                    clock
                        .position(
                            timestamp,
                            timestamp + 100_000,
                            packet * 480,
                            480,
                            false,
                            false
                        )
                        .unwrap(),
                    (packet * 480, None)
                );
            }
        }
    }

    #[test]
    fn native_first_discontinuity_is_startup_but_later_discontinuity_is_loss() {
        let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
        clock.observe_empty(1_489_900_000).unwrap();
        assert_eq!(
            clock
                .position(1_490_000_000, 1_490_100_000, 0, 480, true, false)
                .unwrap(),
            (2_352_000, Some(0))
        );
        assert_eq!(
            clock
                .position(1_590_000_000, 1_590_100_000, 480_000, 480, true, false)
                .unwrap(),
            (2_832_000, None)
        );
    }

    #[test]
    fn native_discontinuity_reaches_wav_timeline_as_loss_instead_of_silence() {
        let root = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::sync_channel(16);
        let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
        let mut samples = Vec::new();
        let (mut timeline, mut expected, mut sequence) = (0, 0, 0);
        let mut level = Instant::now();
        for (timestamp, index, discontinuity) in [
            (1_000_000_000, 0, false),
            (1_000_200_000, 960, false),
            (1_000_600_000, 2880, true),
        ] {
            let (first_sample, silence_before) = clock
                .position(
                    timestamp,
                    timestamp + 100_000,
                    index,
                    480,
                    discontinuity,
                    false,
                )
                .unwrap();
            process_capture_sample_batch_with_gap_reason(
                CaptureSampleBatch {
                    first_sample,
                    samples: vec![123; 480],
                    silence_before,
                },
                CHANNEL_SYSTEM,
                RATE as u32,
                480,
                root.path(),
                &tx,
                &mut samples,
                &mut timeline,
                &mut expected,
                &mut sequence,
                &mut level,
                "system_loopback_discontinuity",
            );
        }
        let events: Vec<_> = rx.try_iter().collect();
        let gaps: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                CaptureEvent::SourceGap {
                    start_ms,
                    end_ms,
                    reason,
                    ..
                } => Some((*start_ms, *end_ms, *reason)),
                _ => None,
            })
            .collect();
        assert_eq!(gaps, vec![(30, 60, "system_loopback_discontinuity")]);
        let chunks: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                CaptureEvent::Chunk(chunk) => Some(chunk),
                _ => None,
            })
            .collect();
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| (chunk.start_ms, chunk.end_ms))
                .collect::<Vec<_>>(),
            vec![(0, 10), (10, 20), (20, 30), (60, 70)]
        );
        assert!(hound::WavReader::open(&chunks[1].file_path)
            .unwrap()
            .samples::<i16>()
            .all(|sample| sample.unwrap() == 0));
        assert!(
            crate::live_meeting::capture_outcome(70, gaps.len(), 0, 0, 0)
                .failure_reason
                .is_some()
        );
    }

    #[test]
    fn native_packet_clock_preserves_idle_but_never_hides_flagged_loss() {
        let mut clock = PacketClock::new(1_000_000_000, 20_000_000, 20_000_000);
        // 49s render idle, then 10ms of actual samples at 48kHz.
        assert_eq!(
            clock
                .position(1_490_000_000, 1_490_100_000, 2_352_000, 480, false, false)
                .unwrap(),
            (2_352_000, Some(0))
        );
        assert_eq!(
            clock
                .position(1_490_100_000, 1_490_800_000, 2_352_480, 480, false, false)
                .unwrap(),
            (2_352_480, None)
        );
        // Clean resumed packet: callback delivery delay cannot alter its offset.
        assert_eq!(
            clock
                .position(1_590_000_000, 1_590_100_000, 2_832_000, 480, false, false)
                .unwrap(),
            (2_832_000, Some(2_352_960))
        );
        // A native discontinuity retains the gap as loss, never silence.
        assert_eq!(
            clock
                .position(1_690_000_000, 1_690_100_000, 3_312_000, 480, true, false)
                .unwrap(),
            (3_312_000, None)
        );
        assert!(clock
            .position(1_690_100_000, 1_690_200_000, 3_312_480, 480, false, true)
            .is_err());
        assert!(clock
            .position(1_690_000_000, 1_690_200_000, 3_312_000, 480, false, false)
            .is_err());
        assert!(clock
            .position(9_000_000_000, 1_690_200_000, 3_312_480, 480, false, false)
            .is_err());
    }
}
