import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { ExternalMeetingToolsPanel } from "../ExternalMeetingToolsPanel";
import { SummaryTools } from "./SummaryTools.ts";
import {
  asrModelsStatus,
  captureRouteInventory,
  captureRouteStart,
  captureRouteStatus,
  captureRouteStop,
  captureRouteValidate,
} from "../../tauri";
import type { LiveSegmentEvent } from "../../tauri";
import type { MeetingSummaries, SummaryRow } from "../../lib/meetingSummaries";
import { liveModelNotice, type AsrModelAvailability } from "../../lib/asrModels";
import { readLiveLanguage, saveLiveLanguage } from "../../lib/liveLanguage";
import { computeTalkMetrics, countSpokenCharacters } from "../../lib/liveTalkMetrics";
import {
  applyRoutedLevelEvent,
  parseRoutedLevelEvent,
  routedMeterView,
  liveMeterView,
  type RoutedLevelState,
} from "../../lib/routedLevels";
import { subscribeRoutedCaptureLevels } from "../../tauri";
import { channelLabelForMeeting, parseMeetLink } from "../../lib/meetLink";
import {
  canRestoreOver,
  labelAfterAppChange,
  loadRoutedPlan,
  restoreRoutedPlan,
  routeRestoreNote,
  ROUTED_MICROPHONE_RESTORE_NOTE,
  saveRoutedPlan,
} from "../../lib/routedPlanMemory";
import type {
  ApplicationIdentity,
  CaptureRoute,
  CaptureRoutePlan,
  CloseReviewPlayer,
  LiveWorkspaceProps,
  NativeCaptureInventory,
  RoutedCaptureStatus,
  RouteErrorCode,
  ValidatedRoutePlan,
  RouteReadiness,
  CaptureDefaultRoles,
  NativeObservation,
  RecordingAnswerSource,
  ReviewError,
  ReviewErrorCode,
} from "./contracts";
import { ROUTE_ERROR_MESSAGES as routeErrorMessages } from "./contracts";
import "./LiveWorkspace.css";

function scaleLivePeak(value: number): number {
  const clamped = Math.min(100, Math.max(0, Number.isFinite(value) ? value : 0));
  return Math.round(Math.sqrt(clamped / 100) * 100);
}

function appendLivePeak(history: readonly number[], value: number, limit: number): number[] {
  const next = history.length >= limit ? history.slice(history.length - limit + 1) : history.slice();
  next.push(value);
  return next;
}

export type LiveWorkspaceAdapterProps = {
  projectId: string | null;
  ensureProject?: () => Promise<string>;
  onRoutedCaptureStopped?: (status: RoutedCaptureStatus) => void;
  closeReviewPlayer?: CloseReviewPlayer;
  transcriptLoading?: boolean;
  transcriptIncomplete?: boolean;
  visible?: boolean;
};

type CaptureSourceMode = "mic" | "system" | "application" | "routed";

type RoutedRouteDraft = {
  processId: number | null;
  endpointId: string;
  label: string;
  sourceId: string;
  /** Why a remembered route could not be restored as it was (#129). */
  restoreNote?: string | null;
  /** The row came from the remembered plan; its label is the user's text. */
  restored?: boolean;
};

type RoutedMicrophoneDraft = {
  endpointId: string;
  sourceId: string;
};

function createRoutedRouteDraft(): RoutedRouteDraft {
  return {
    processId: null,
    endpointId: "",
    label: "",
    sourceId: crypto.randomUUID(),
  };
}

function routePlanSourceIds(plan: CaptureRoutePlan): string[] {
  return [
    ...plan.routes.map((route) => route.sourceId),
    ...(plan.microphone ? [plan.microphone.sourceId] : []),
  ];
}

/**
 * Source ids are single-use. Once a plan reaches native start, native may have
 * registered its ids to that recording, so every id in it is spent whatever the
 * outcome. Native rejects a spent id; the UI must never send one again.
 */
function freshSourceIdsFor(plan: CaptureRoutePlan): Map<string, string> {
  return new Map(routePlanSourceIds(plan).map((sourceId) => [sourceId, crypto.randomUUID()]));
}

function withReplacedSourceId<T extends { sourceId: string }>(row: T, replacements: ReadonlyMap<string, string>): T {
  const sourceId = replacements.get(row.sourceId);
  return sourceId ? { ...row, sourceId } : row;
}

function routePlanSourceLabels(plan: CaptureRoutePlan): Record<string, string> {
  const labels: Record<string, string> = {};
  for (const route of plan.routes) labels[route.sourceId] = route.label;
  if (plan.microphone) labels[plan.microphone.sourceId] = plan.microphone.label;
  return labels;
}

function knownObservation<T>(observation: NativeObservation<T> | null | undefined): T | null {
  return observation?.status === "known" ? observation.value : null;
}

function routePlanForDrafts(
  drafts: RoutedRouteDraft[],
  identities: ReadonlyMap<number, ApplicationIdentity>,
  microphoneDraft: RoutedMicrophoneDraft,
): CaptureRoutePlan | null {
  if (drafts.length < 1 || drafts.length > 2) return null;
  const routes: CaptureRoute[] = [];
  for (const draft of drafts) {
    const application = draft.processId === null ? undefined : identities.get(draft.processId);
    const label = draft.label.trim().slice(0, 64);
    if (!application || !draft.endpointId || !label) return null;
    routes.push({
      sourceId: draft.sourceId,
      label,
      endpointId: draft.endpointId,
      application,
      allowedChildren: [],
    });
  }
  if (microphoneDraft.endpointId && !microphoneDraft.sourceId) return null;
  return {
    policyVersion: 1,
    routes,
    microphone: microphoneDraft.endpointId
      ? {
        sourceId: microphoneDraft.sourceId,
        label: "ไมโครโฟน",
        endpointId: microphoneDraft.endpointId,
      }
      : null,
  };
}

function routeErrorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (typeof error === "object" && error !== null) {
    const candidate = error as Record<string, unknown>;
    if (typeof candidate.code === "string" && typeof candidate.message === "string") {
      const translated = routeErrorMessages[candidate.code as RouteErrorCode];
      return translated
        ? `${translated} — ${candidate.message}`
        : `การทำงานของเส้นทางไม่สำเร็จ — ${candidate.message}`;
    }
    if (typeof candidate.message === "string") return candidate.message;
  }
  return "การทำงานของเส้นทางไม่สำเร็จ";
}

function routeStatusIsActive(status: RoutedCaptureStatus): boolean {
  return status.phase === "starting" || status.phase === "recording" || status.phase === "stopping";
}

function routedPhaseLabel(phase: string): string {
  const labels: Record<string, string> = {
    starting: "กำลังเตรียมเส้นทาง",
    recording: "กำลังบันทึกผ่านอุปกรณ์เฉพาะ",
    stopping: "กำลังหยุดบันทึกผ่านอุปกรณ์เฉพาะ",
    completed: "บันทึกเสร็จแล้ว",
    partial: "บันทึกได้บางส่วน",
    failed: "การบันทึกล้มเหลว",
  };
  return labels[phase] ?? "สถานะการบันทึกเส้นทาง";
}

function routedSourceState(source: RoutedCaptureStatus["sources"][number]): string {
  if (source.firstFailure) return `ล้มเหลว — ${source.firstFailure}`;
  if (source.drained) return "ระบายข้อมูลเสร็จแล้ว";
  if (source.ready) return "พร้อมบันทึก";
  if (source.kind === "microphone") return "รอเสียงจากไมโครโฟน";
  return "รอให้แอปเริ่มเล่นเสียงผ่านอุปกรณ์นี้";
}

function routedDuration(source: RoutedCaptureStatus["sources"][number]): string {
  return source.durableCountsKnown ? `${(source.durableFrames / 48000).toFixed(2)} วินาที` : "—";
}

function routedSourceLabel(
  source: RoutedCaptureStatus["sources"][number],
  labels: Readonly<Record<string, string>>,
  draft: RoutedRouteDraft | undefined,
): string {
  return source.kind === "microphone" ? "ไมโครโฟน" : labels[source.sourceId] || draft?.label.trim() || source.sourceId;
}

function RoutedLevelMeter({ label, level, now }: { label: string; level: RoutedLevelState[string] | undefined; now: number }) {
  const view = routedMeterView(level, now);
  return (
    <span
      className={`live-workspace__routed-meter live-workspace__routed-meter--${view.bucket}`}
      role="meter"
      aria-label={`ระดับเสียง ${label}`}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={view.fillPercent}
      aria-valuetext={view.text}
    >
      <span className="live-workspace__routed-meter-fill" style={{ width: `${view.fillPercent}%` }} aria-hidden="true" />
      <span className="live-workspace__routed-meter-hold" style={{ left: `${view.holdPercent}%` }} aria-hidden="true" />
      <span className="live-workspace__routed-meter-text">{view.text}</span>
    </span>
  );
}

const MIC_SILENCE_WARNING_MS = 5000;

function LiveHeaderMeter({ label, view }: { label: string; view: ReturnType<typeof liveMeterView> }) {
  return (
    <li className={`live-workspace__header-meter${view.audible ? " is-audible" : ""}`}>
      <span>{label}</span>
      <span
        className="live-workspace__header-meter-bar"
        role="meter"
        aria-label={`ระดับเสียง ${label}`}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={view.fillPercent}
        aria-valuetext={view.text}
      >
        <span className="live-workspace__header-meter-fill" style={{ width: `${view.fillPercent}%` }} aria-hidden="true" />
      </span>
      <span aria-hidden="true">{view.text}</span>
    </li>
  );
}

function RoutedCaptureStatusView({
  status,
  drafts,
  labels,
  levels,
  now,
}: {
  status: RoutedCaptureStatus;
  drafts: RoutedRouteDraft[];
  labels: Readonly<Record<string, string>>;
  levels: RoutedLevelState;
  now: number;
}) {
  return (
    <section className="live-workspace__routed-status" aria-label="สถานะการบันทึกผ่านอุปกรณ์เฉพาะ">
      <div role="status" aria-live="polite">
        <p><strong>สถานะ:</strong> {routedPhaseLabel(status.phase)} · {status.phase}</p>
        <p><strong>ระยะเวลา:</strong> {formatClock(status.durationMs)} ({status.durationMs} ms)</p>
        {status.sources.map((source) => {
          const draft = drafts.find((row) => row.sourceId === source.sourceId);
          return (
            <p key={`${source.sourceId}:${source.epoch}`}>
              <strong>{routedSourceLabel(source, labels, draft)}</strong>
              {" · "}{routedSourceState(source)}
              {" · เสียงที่บันทึกได้ "}{routedDuration(source)}
            </p>
          );
        })}
        <p className="live-workspace__muted">
          แถบระดับเสียงแสดงเฉพาะค่าความดัง ไม่เก็บและไม่ส่งเสียงจริง
        </p>
      </div>
      {status.phase === "recording" ? (
        // Deliberately outside the aria-live status block: levels change about
        // ten times a second and must not be announced.
        <ul className="live-workspace__routed-levels" aria-label="ระดับเสียงแต่ละแหล่ง">
          {status.sources.filter((source) => !source.firstFailure).map((source) => {
            const label = routedSourceLabel(source, labels, drafts.find((row) => row.sourceId === source.sourceId));
            return (
              <li key={`level:${source.sourceId}:${source.epoch}`}>
                <span className="live-workspace__routed-level-label">{label}</span>
                <RoutedLevelMeter label={label} level={levels[source.sourceId]} now={now} />
              </li>
            );
          })}
        </ul>
      ) : null}
      {status.firstFailure ? (
        <p className="live-workspace__device-issue" role="alert">{status.firstFailure}</p>
      ) : null}
      {status.warnings.length > 0 ? (
        <ul className="live-workspace__routed-warnings" aria-label="คำเตือนการบันทึก">
          {status.warnings.map((warning, index) => <li key={`route-warning-${index}`}>{warning}</li>)}
        </ul>
      ) : null}
    </section>
  );
}

export type LiveSummaryDisclosure = {
  key: string;
  tone: "muted" | "notice";
  message: string;
};

export type LiveSummaryPresentation = {
  currentRows: SummaryRow[];
  disclosures: LiveSummaryDisclosure[];
};

function LiveChannelWaveform({
  label,
  sample,
  history,
}: {
  label: string;
  sample: LiveWorkspaceProps["liveAudioLevels"]["mic"];
  history: readonly number[];
}) {
  return (
    <section className="live-workspace__channel-waveform" aria-label={`waveform ${label}`}>
      <div className="live-workspace__waveform-heading">
        <h3>{label}</h3>
        <span>{sample ? `${sample.levelPercent}%` : "รอสัญญาณเสียง"}</span>
      </div>
      <div
        className="live-workspace__waveform-bars"
        role="meter"
        aria-label={`ระดับเสียง ${label}`}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={sample?.levelPercent ?? 0}
      >
        {history.length === 0 ? (
          <span className="live-workspace__waveform-empty">ยังไม่มีตัวอย่างเสียงจากช่องนี้</span>
        ) : history.map((level, index) => (
          <span
            key={`${label}-${index}`}
            className="live-workspace__waveform-bar"
            style={{ height: `${Math.max(2, level)}%` }}
            aria-hidden="true"
          />
        ))}
      </div>
    </section>
  );
}

const PHASE_LABELS: Record<string, string> = {
  idle: "พร้อมเริ่มประชุม",
  starting: "กำลังเริ่มบันทึก",
  listening: "กำลังบันทึก",
  degraded: "กำลังบันทึก — การถอดสดมีปัญหา",
  transcribing: "กำลังประมวลผลเสียงช่วงสุดท้าย",
  stopping: "กำลังหยุดบันทึก",
  stopped: "หยุดบันทึกแล้ว",
  error: "เกิดข้อผิดพลาด",
};

const ERROR_LABELS: Record<ReviewErrorCode, string> = {
  INVALID_ARGUMENT: "ข้อมูลที่ส่งไม่ถูกต้อง",
  PROJECT_NOT_FOUND: "ไม่พบโครงการ",
  RECORDING_NOT_FOUND: "ไม่พบการบันทึก",
  SCOPE_MISMATCH: "ขอบเขตการบันทึกไม่ตรงกัน",
  STORAGE_READ_FAILED: "อ่านข้อมูลในเครื่องไม่สำเร็จ",
  INVALID_RECORDING_METADATA: "ข้อมูลการบันทึกไม่สมบูรณ์",
  RESOURCE_LIMIT: "ข้อมูลเกินขอบเขตที่รองรับ",
  CURSOR_INVALID: "รายการประวัติไม่ถูกต้อง",
  CURSOR_EXPIRED: "รายการประวัติหมดอายุ",
  NATIVE_UNAVAILABLE: "ความสามารถนี้ใช้ได้ในแอปเดสก์ท็อปเท่านั้น",
  LEGACY_COMMAND_FAILED: "คำสั่งเดสก์ท็อปทำงานไม่สำเร็จ",
  NO_EVIDENCE: "ยังไม่มีหลักฐานเพียงพอ",
  PROVIDER_UNAVAILABLE: "ยังไม่พบตัวสรุปในเครื่อง ติดตั้ง Ollama (ollama.com) แล้วรัน ollama pull llama3.1:8b",
  PROVIDER_FAILED: "ตัวประมวลผลในเครื่องทำงานไม่สำเร็จ",
  MODEL_OUTPUT_INVALID: "ผลลัพธ์จากโมเดลไม่ถูกต้อง",
  PLAYBACK_OUTPUT_UNSUPPORTED: "อุปกรณ์เสียงไม่รองรับอัตราสุ่มนี้",
  PLAYBACK_FORMAT_UNSUPPORTED: "ยังเล่นรูปแบบเสียงนี้ไม่ได้",
  PLAYBACK_TIMELINE_INVALID: "ลำดับเวลาของเสียงไม่ถูกต้อง",
  PLAYBACK_SOURCE_MISSING: "ไม่พบไฟล์เสียงของการบันทึก",
  PLAYBACK_PATH_DENIED: "ไฟล์เสียงอยู่นอกพื้นที่ที่อนุญาต",
  PLAYBACK_BUFFER_UNDERRUN: "เสียงมาไม่ทัน จึงหยุดการเล่น",
  PLAYBACK_STALE_EPOCH: "สถานะเครื่องเล่นเสียงเก่าเกินไป",
  PLAYBACK_HANDLE_INVALID: "เครื่องเล่นเสียงนี้ไม่พร้อมใช้งาน",
  PLAYBACK_IO_FAILED: "อ่านเสียงไม่สำเร็จ",
  PLAYBACK_CLOSE_UNCONFIRMED: "ยังยืนยันการปิดเครื่องเล่นไม่ได้ โปรดลองอีกครั้ง",
  PLAYBACK_DEVICE_LOST: "อุปกรณ์เสียงหลุดการเชื่อมต่อ",
  PLAYBACK_CAPTURE_ACTIVE: "เล่นเสียงไม่ได้ระหว่างบันทึก",
  PLAYBACK_BUSY: "กรุณาปิดเครื่องเล่นเสียงก่อน",
  PLAYBACK_OPEN_TIMEOUT: "เตรียมเครื่องเล่นเสียงไม่ทันเวลา",
};

let requestSequence = 0;

function newRequestId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  requestSequence += 1;
  return "live-question-" + requestSequence;
}

function formatRate(charsPerMinute: number | null): string {
  return charsPerMinute === null ? "ไม่มีข้อมูล" : String(Math.round(charsPerMinute)) + " ตัว/นาที";
}

function formatClock(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
}

function channelLabel(channel: string): string {
  if (channel === "mic") return "ไมโครโฟน";
  if (channel === "system") return "เสียงระบบ";
  if (channel === "file") return "ไฟล์";
  return "เสียงที่บันทึกไว้";
}

function describeError(error: ReviewError): string {
  const label = ERROR_LABELS[error.code];
  return label + (error.message ? " — " + error.message : "");
}

function isRunning(phase: LiveWorkspaceProps["phase"]): boolean {
  return phase === "starting" || phase === "listening" || phase === "degraded";
}

export function getLiveSummaryPresentation(
  summaries: MeetingSummaries,
  recordingId: string | null,
): LiveSummaryPresentation {
  const summaryKinds = Array.from(new Set(summaries.rows.map((row) => row.kind)));
  const currentRows = summaryKinds.flatMap((kind) => {
    const current = summaries.rows.find((row) => (
      row.recordingId === recordingId &&
      row.kind === kind &&
      !row.superseded
    ));
    return current ? [current] : [];
  });
  const disclosures: LiveSummaryDisclosure[] = [];
  if (summaries.otherRecordings > 0) {
    disclosures.push({
      key: "other-recordings",
      tone: "muted",
      message: "มีสรุปของการบันทึกอื่นในโครงการ " + summaries.otherRecordings + " รายการ — ไม่แสดงเป็นของรายการนี้",
    });
  }
  if (summaries.unattributable > 0 && summaries.attributionComplete) {
    disclosures.push({
      key: "unattributable",
      tone: "notice",
      message: "มีสรุป " + summaries.unattributable + " รายการที่ไม่ทราบว่ามาจากการบันทึกใด",
    });
  }
  if (!summaries.attributionComplete) {
    disclosures.push({
      key: "incomplete-attribution",
      tone: "notice",
      message: "การตรวจสอบที่มาของสรุปยังไม่ครบ จึงไม่สรุปว่าข้อมูลที่หายเป็นข้อมูลเสีย",
    });
  }
  return { currentRows, disclosures };
}

function sourceTime(source: RecordingAnswerSource): string {
  return formatClock(source.startMs) + "–" + formatClock(source.endMs);
}

function parseSummaryItems(content: string): {
  items: Array<Record<string, unknown>>;
  error: boolean;
  raw: string;
} {
  try {
    const value: unknown = JSON.parse(content || "[]");
    if (!Array.isArray(value)) {
      return { items: [], error: true, raw: content };
    }
    return {
      items: value.filter((item): item is Record<string, unknown> => (
        typeof item === "object" && item !== null
      )),
      error: false,
      raw: content,
    };
  } catch {
    return { items: [], error: true, raw: content };
  }
}

function stringValue(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function SummaryRowView({ row }: { row: SummaryRow }) {
  if (row.kind === "whole_story") {
    return (
      <div className="live-workspace__summary-section">
        <h4>ภาพรวม</h4>
        <p>{row.content}</p>
      </div>
    );
  }

  const parsed = parseSummaryItems(row.content);
  const title = row.kind === "timeline" ? "ประเด็นสำคัญ" : "งานที่ต้องทำ";
  if (parsed.error) {
    return (
      <div className="live-workspace__summary-section live-workspace__summary-section--error">
        <h4>{title} — อ่านข้อมูลไม่สำเร็จ</h4>
        <p>ข้อมูลส่วนนี้มีรูปแบบไม่สมบูรณ์ จึงไม่ตีความเป็นรายการ</p>
        <details>
          <summary>ดูข้อความดิบอย่างปลอดภัย</summary>
          <pre>{parsed.raw}</pre>
        </details>
      </div>
    );
  }

  return (
    <div className="live-workspace__summary-section">
      <h4>{title}</h4>
      {parsed.items.length > 0 ? (
        <ul>
          {parsed.items.map((item, index) => {
            const text = stringValue(item.point) || stringValue(item.item);
            const owner = stringValue(item.owner);
            return (
              <li key={String(row.id) + "-" + String(index)}>
                {text || "รายการที่ไม่มีข้อความ"}
                {owner ? <strong> — {owner}</strong> : null}
              </li>
            );
          })}
        </ul>
      ) : (
        <p className="live-workspace__muted">ยังไม่มีรายการในส่วนนี้</p>
      )}
    </div>
  );
}

function CapabilityNotice({
  capability,
  children,
}: {
  capability: { available: boolean; reasonCode: string | null };
  children: ReactNode;
}) {
  if (capability.available) return null;
  return (
    <p className="live-workspace__disabled-reason" role="status">
      {children}
      {capability.reasonCode ? " (" + capability.reasonCode + ")" : null}
    </p>
  );
}

export function LiveWorkspace({
  selection,
  phase,
  elapsedMs,
  devices,
  captureDevices,
  liveAudioLevels,
  captureDevicesLoading,
  captureDevicesError,
  refreshCaptureDevices,
  segmentFeed,
  topic,
  summaries: summaryState,
  ask,
  capabilities,
  operationErrors,
  actions,
  closeReviewPlayer,
  transcriptLoading = false,
  transcriptIncomplete = false,
  visible = true,
  projectId,
  ensureProject,
  onRoutedCaptureStopped,
}: LiveWorkspaceProps & LiveWorkspaceAdapterProps) {
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const feedRef = useRef<HTMLDivElement | null>(null);
  const nearBottomRef = useRef(true);
  const previousSegmentCountRef = useRef(segmentFeed.length);
  const [activeTab, setActiveTab] = useState<"capture" | "transcript" | "insights">("capture");
  const [captureSourceMode, setCaptureSourceMode] = useState<CaptureSourceMode>("mic");
  const [applicationProcessId, setApplicationProcessId] = useState<number | null>(null);
  const [meetLinkInput, setMeetLinkInput] = useState("");
  const [activeMeetUrl, setActiveMeetUrl] = useState<string | null>(null);
  const [routeDrafts, setRouteDrafts] = useState<RoutedRouteDraft[]>([]);
  const [routedMicrophone, setRoutedMicrophone] = useState<RoutedMicrophoneDraft>({
    endpointId: "",
    sourceId: "",
  });
  const [routeInventory, setRouteInventory] = useState<NativeCaptureInventory | null>(null);
  const [routeInventoryLoading, setRouteInventoryLoading] = useState(false);
  const [routeInventoryError, setRouteInventoryError] = useState<string | null>(null);
  const [routeValidation, setRouteValidation] = useState<ValidatedRoutePlan | null>(null);
  const [routeValidationPlanKey, setRouteValidationPlanKey] = useState<string | null>(null);
  const [routeValidationLoading, setRouteValidationLoading] = useState(false);
  const [routeError, setRouteError] = useState<string | null>(null);
  const [routedStatus, setRoutedStatus] = useState<RoutedCaptureStatus | null>(null);
  const [routedLevels, setRoutedLevels] = useState<RoutedLevelState>({});
  const [routedLevelNow, setRoutedLevelNow] = useState(() => performance.now());
  const [routedActive, setRoutedActive] = useState(false);
  const [routedStarting, setRoutedStarting] = useState(false);
  const [routedStopping, setRoutedStopping] = useState(false);
  const [routeStatusLoading, setRouteStatusLoading] = useState(true);
  const [routedCompletedMessage, setRoutedCompletedMessage] = useState<string | null>(null);
  const [routedSourceLabels, setRoutedSourceLabels] = useState<Record<string, string>>({});
  const [routedMicrophoneRestoreNote, setRoutedMicrophoneRestoreNote] = useState<string | null>(null);
  const [routedPlanRestored, setRoutedPlanRestored] = useState(false);
  const routedPlanRestoreAttemptedRef = useRef(false);
  const routeInventoryInitialReadRef = useRef(false);
  const routeInventoryRequestRef = useRef(0);
  const [waveformHistory, setWaveformHistory] = useState<{ mic: number[]; system: number[] }>({
    mic: [],
    system: [],
  });
  const lastWaveformSampleRef = useRef<{ mic: number | null; system: number | null }>({
    mic: null,
    system: null,
  });
  const [micDeviceId, setMicDeviceId] = useState("");
  const [systemDeviceId, setSystemDeviceId] = useState("");
  const [language, setLanguage] = useState(() => readLiveLanguage());
  const [asrModels, setAsrModels] = useState<AsrModelAvailability[] | null>(null);
  useEffect(() => {
    let cancelled = false;
    void asrModelsStatus()
      .then((overview) => {
        if (!cancelled && overview) setAsrModels(overview.models);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);
  const [transcriptProfile, setTranscriptProfile] = useState<"chunked" | "revisioned">("chunked");
  const [privacyAcknowledged, setPrivacyAcknowledged] = useState(true);
  const [question, setQuestion] = useState("");
  const [leavePrompt, setLeavePrompt] = useState(false);
  const [showReturnToLatest, setShowReturnToLatest] = useState(false);

  const selectCaptureSourceMode = (mode: CaptureSourceMode) => {
    if (mode === "routed" && routeDrafts.length === 0) {
      try {
        setRouteDrafts([createRoutedRouteDraft()]);
      } catch {
        setRouteError("เบราว์เซอร์นี้สร้างรหัสเส้นทางแบบ UUID ไม่ได้");
      }
    }
    setCaptureSourceMode(mode);
    setRoutedCompletedMessage(null);
  };

  const readRouteInventory = useCallback(async (processIds: number[]) => {
    const request = ++routeInventoryRequestRef.current;
    setRouteInventoryLoading(true);
    setRouteInventoryError(null);
    try {
      const inventory = await captureRouteInventory(Array.from(new Set(processIds)));
      if (request !== routeInventoryRequestRef.current) return;
      setRouteInventory(inventory);
      if (inventory.errors.length > 0) setRouteInventoryError(null);
    } catch (error) {
      if (request === routeInventoryRequestRef.current) {
        setRouteInventory(null);
        setRouteInventoryError(routeErrorText(error));
      }
    } finally {
      if (request === routeInventoryRequestRef.current) setRouteInventoryLoading(false);
    }
  }, []);

  const refreshRoutedInventories = async () => {
    setRouteValidation(null);
    setRouteValidationPlanKey(null);
    setRouteError(null);
    setRouteInventoryError(null);
    setRouteInventoryLoading(true);
    const devicesNow = await refreshCaptureDevices();
    if (!devicesNow) {
      setRouteInventoryLoading(false);
      setRouteInventoryError("อ่านรายการแอปไม่สำเร็จ โปรดลองรีเฟรชอีกครั้ง");
      return;
    }
    await readRouteInventory(devicesNow.applications.map((application) => application.processId));
  };

  useEffect(() => {
    if (!captureDevices || routeInventoryInitialReadRef.current) return;
    routeInventoryInitialReadRef.current = true;
    void readRouteInventory(captureDevices.applications.map((application) => application.processId));
  }, [captureDevices, readRouteInventory]);

  // #129: bring back the last validated plan once, after the first inventory
  // read, unless a routed recording is already running or the user has
  // started editing. The restored drafts carry fresh source ids and no
  // validation, so Start stays disabled until "ตรวจเส้นทาง" passes again.
  useEffect(() => {
    if (routedPlanRestoreAttemptedRef.current) return;
    if (routeStatusLoading || routeInventoryLoading || !routeInventory || !captureDevices) return;
    routedPlanRestoreAttemptedRef.current = true;
    if (routedActive) return;
    if (!canRestoreOver(routeDrafts, routedMicrophone.endpointId, routedActive)) return;
    const saved = loadRoutedPlan();
    if (!saved) return;
    const identities = new Map<number, ApplicationIdentity>();
    for (const process of routeInventory.processes) {
      const identity = knownObservation(process.identity);
      if (identity) identities.set(process.pid, identity);
    }
    const defaults = knownObservation(routeInventory.defaults);
    const restored = restoreRoutedPlan(saved, {
      applications: captureDevices.applications.flatMap((application) => {
        const identity = identities.get(application.processId);
        return identity ? [{ processId: application.processId, imagePath: identity.imagePath }] : [];
      }),
      endpointIds: routeInventory.endpoints
        .filter((endpoint) => knownObservation(endpoint.state) === "active")
        .map((endpoint) => endpoint.id),
      defaultEndpointIds: defaults ? Object.values(defaults) : [],
      inputIds: routeInventory.inputs
        .filter((endpoint) => knownObservation(endpoint.state) === "active")
        .map((endpoint) => endpoint.id),
    });
    let drafts: RoutedRouteDraft[];
    let microphone: RoutedMicrophoneDraft;
    try {
      drafts = restored.routes.map((route) => ({
        processId: route.processId,
        endpointId: route.endpointId,
        label: route.label,
        sourceId: crypto.randomUUID(),
        restoreNote: routeRestoreNote(route),
        restored: true,
      }));
      microphone = {
        endpointId: restored.microphoneEndpointId,
        sourceId: restored.microphoneEndpointId ? crypto.randomUUID() : "",
      };
    } catch {
      return;
    }
    setRouteDrafts(drafts);
    setRoutedMicrophone(microphone);
    setRoutedMicrophoneRestoreNote(restored.microphoneMissing ? ROUTED_MICROPHONE_RESTORE_NOTE : null);
    setRoutedPlanRestored(true);
    setRouteValidation(null);
    setRouteValidationPlanKey(null);
  }, [
    captureDevices,
    routeDrafts,
    routeInventory,
    routeInventoryLoading,
    routeStatusLoading,
    routedActive,
    routedMicrophone.endpointId,
  ]);

  useEffect(() => {
    let current = true;
    void captureRouteStatus().then((status) => {
      if (!current || !status || !routeStatusIsActive(status)) return;
      setRoutedStatus(status);
      setRoutedActive(true);
      setCaptureSourceMode("routed");
      setRouteDrafts((drafts) => drafts.length > 0 ? drafts : [createRoutedRouteDraft()]);
    }).catch(() => undefined).finally(() => {
      if (current) setRouteStatusLoading(false);
    });
    return () => { current = false; };
  }, []);

  const routedRecordingId = routedStatus?.recordingId ?? null;
  useEffect(() => {
    if (!routedActive || routedStopping || !routedRecordingId) {
      setRoutedLevels({});
      return undefined;
    }
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void subscribeRoutedCaptureLevels((payload) => {
      const event = parseRoutedLevelEvent(payload, routedRecordingId);
      if (!event) return;
      const now = performance.now();
      setRoutedLevels((current) => applyRoutedLevelEvent(current, event, now));
      setRoutedLevelNow(now);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    }).catch(() => undefined);
    // Re-render once a second so a silent or stalled source falls back to "no data".
    const staleTimer = window.setInterval(() => setRoutedLevelNow(performance.now()), 1000);
    return () => {
      disposed = true;
      unlisten?.();
      window.clearInterval(staleTimer);
      setRoutedLevels({});
    };
  }, [routedActive, routedStopping, routedRecordingId]);

  useEffect(() => {
    if (!routedActive || routedStopping) return undefined;
    let current = true;
    let inFlight = false;
    const poll = async () => {
      if (inFlight) return;
      inFlight = true;
      try {
        const status = await captureRouteStatus();
        if (current && status) setRoutedStatus(status);
      } catch (error) {
        if (current) setRouteError(routeErrorText(error));
      } finally {
        inFlight = false;
      }
    };
    const timer = window.setInterval(() => void poll(), 1000);
    return () => {
      current = false;
      window.clearInterval(timer);
    };
  }, [routedActive, routedStopping]);

  const handleTabKeyDown = (
    event: ReactKeyboardEvent<HTMLButtonElement>,
    current: "capture" | "transcript" | "insights",
  ) => {
    const tabs = ["capture", "transcript", "insights"] as const;
    const currentIndex = tabs.indexOf(current);
    const nextIndex = event.key === "ArrowRight"
      ? (currentIndex + 1) % tabs.length
      : event.key === "ArrowLeft"
        ? (currentIndex - 1 + tabs.length) % tabs.length
        : event.key === "Home"
          ? 0
          : event.key === "End"
            ? tabs.length - 1
            : -1;
    if (nextIndex < 0) return;
    event.preventDefault();
    const next = tabs[nextIndex];
    if (!next) return;
    setActiveTab(next);
    document.getElementById(`live-tab-${next}`)?.focus();
  };

  const handleSourceTabKeyDown = (
    event: ReactKeyboardEvent<HTMLButtonElement>,
    current: CaptureSourceMode,
  ) => {
    const tabs = ["mic", "system", "application", "routed"] as const;
    const currentIndex = tabs.indexOf(current);
    const nextIndex = event.key === "ArrowRight"
      ? (currentIndex + 1) % tabs.length
      : event.key === "ArrowLeft"
        ? (currentIndex - 1 + tabs.length) % tabs.length
        : event.key === "Home"
          ? 0
          : event.key === "End"
            ? tabs.length - 1
            : -1;
    if (nextIndex < 0) return;
    event.preventDefault();
    const next = tabs[nextIndex];
    if (!next) return;
    selectCaptureSourceMode(next);
    document.getElementById(`live-source-tab-${next}`)?.focus();
  };

  useEffect(() => {
    if (!captureDevices) return;
    setMicDeviceId(captureDevices.selectedMicDeviceId ?? "");
    setSystemDeviceId(captureDevices.selectedSystemDeviceId ?? "");
  }, [captureDevices?.selectedMicDeviceId, captureDevices?.selectedSystemDeviceId]);

  useEffect(() => {
    setWaveformHistory({ mic: [], system: [] });
    lastWaveformSampleRef.current = { mic: null, system: null };
  }, [selection?.projectId, selection?.recordingId]);

  useEffect(() => {
    for (const channel of ["mic", "system"] as const) {
      const sample = liveAudioLevels[channel];
      if (!sample || lastWaveformSampleRef.current[channel] === sample.observedAt) continue;
      lastWaveformSampleRef.current[channel] = sample.observedAt;
      setWaveformHistory((current) => ({
        ...current,
        [channel]: sample.waveform.reduce(
          (history, peak) => appendLivePeak(history, scaleLivePeak(peak), 144),
          current[channel],
        ),
      }));
    }
  }, [liveAudioLevels.mic?.observedAt, liveAudioLevels.system?.observedAt]);

  const captureCapability = capabilities.capture ?? { available: true, reasonCode: null };
  const askCapability = capabilities.recordingAsk ?? {
    available: Boolean(selection),
    reasonCode: selection ? null : "RECORDING_NOT_FOUND",
  };
  const summaryCapability = capabilities.summary ?? {
    available: Boolean(selection),
    reasonCode: selection ? null : "RECORDING_NOT_FOUND",
  };
  const latestError = operationErrors.length > 0
    ? operationErrors[operationErrors.length - 1]
    : null;
  const running = isRunning(phase);
  const stopPending = phase === "stopping" || phase === "transcribing";
  const headerMeters = running
    ? ([["mic", "ไมค์"], ["system", "เสียงระบบ"]] as const)
      .filter(([channel]) => devices[channel] !== null)
      .map(([channel, label]) => ({ channel, label, view: liveMeterView(liveAudioLevels[channel]) }))
    : [];
  const micHeardAt = liveMeterView(liveAudioLevels.mic).audible ? liveAudioLevels.mic?.observedAt : null;
  const micCaptured = running && devices.mic !== null;
  const [micSilent, setMicSilent] = useState(false);
  useEffect(() => {
    setMicSilent(false);
    if (!micCaptured) return;
    // Every audible sample restarts the countdown; silence or no samples lets it expire.
    const timer = window.setTimeout(() => setMicSilent(true), MIC_SILENCE_WARNING_MS);
    return () => window.clearTimeout(timer);
  }, [micCaptured, micHeardAt]);
  const captureBusy = running || stopPending || routedActive || routedStarting || routedStopping || routeStatusLoading;
  const hasSelection = selection !== null;

  useEffect(() => {
    if (visible) headingRef.current?.focus();
  }, [visible]);

  useEffect(() => {
    const node = feedRef.current;
    if (!node) return;
    const receivedNewSegments = segmentFeed.length > previousSegmentCountRef.current;
    previousSegmentCountRef.current = segmentFeed.length;
    if (nearBottomRef.current) {
      node.scrollTop = node.scrollHeight;
      setShowReturnToLatest(false);
    } else if (receivedNewSegments) {
      setShowReturnToLatest(true);
    }
  }, [segmentFeed.length]);

  useEffect(() => {
    if (!leavePrompt) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setLeavePrompt(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [leavePrompt]);

  const handleFeedScroll = () => {
    const node = feedRef.current;
    if (!node) return;
    const nearBottom = node.scrollHeight - node.scrollTop - node.clientHeight < 48;
    nearBottomRef.current = nearBottom;
    setShowReturnToLatest(!nearBottom && segmentFeed.length > 0);
  };

  const returnToLatest = () => {
    const node = feedRef.current;
    if (node) node.scrollTop = node.scrollHeight;
    nearBottomRef.current = true;
    setShowReturnToLatest(false);
  };

  const handleStart = async () => {
    if (meetLinkInvalid || captureSourceMode === "routed" || captureBusy || !privacyAcknowledged || !captureCapability.available || !canStartSelectedSource) return;
    try {
      await actions.start(
        {
          captureSystem: captureSourceMode !== "mic",
          language: language === "auto" ? undefined : language,
          transcriptProfile,
          micDeviceId: micDeviceId || undefined,
          systemDeviceId: systemDeviceId || undefined,
          applicationProcessId: captureSourceMode === "application" ? applicationProcessId ?? undefined : undefined,
          meetLink: meetLinkParse.ok ? meetLinkParse.link.url : undefined,
      },
        closeReviewPlayer ?? (async () => ({ closed: false })),
      );
      setActiveMeetUrl(meetLinkParse.ok ? meetLinkParse.link.url : null);
      setActiveTab("transcript");
    } catch {
      // The panel owns the safe error state. Keep the form and question intact.
    }
  };

  const handleRoutedStop = async () => {
    if (!routedActive || routedStopping) return;
    setRoutedActive(false);
    setRoutedStopping(true);
    setRouteError(null);
    try {
      const finalStatus = await captureRouteStop();
      setRoutedStatus(finalStatus);
      setRoutedCompletedMessage(
        finalStatus.transcriptionJobId
          ? "บันทึกเสียงแล้ว · กำลังเข้าคิวถอดความจากแหล่งเสียงที่บันทึก"
          : finalStatus.transcriptionJobError
            ? "บันทึกเสียงแล้ว · ส่งงานถอดความเข้าคิวไม่สำเร็จ"
            : finalStatus.phase === "completed"
              ? "บันทึกเสียงแล้ว · ยังไม่มีงานถอดความในคิว"
              : `บันทึกสิ้นสุดสถานะ ${finalStatus.phase} · ไม่เริ่มถอดความอัตโนมัติ`,
      );
      onRoutedCaptureStopped?.(finalStatus);
    } catch (error) {
      setRouteError(routeErrorText(error));
      setRoutedActive(true);
    } finally {
      setRoutedStopping(false);
    }
  };

  const handleStop = async () => {
    if (routedActive) {
      await handleRoutedStop();
      return;
    }
    if (stopPending || routedStopping) return;
    try {
      await actions.stop();
    } catch {
      // The panel owns the safe error state.
    }
  };

  const handleAsk = async () => {
    const trimmed = question.trim();
    if (!selection || !trimmed || ask.status === "loading" || !askCapability.available) return;
    try {
      await actions.ask(selection, trimmed, newRequestId());
    } catch {
      // The panel keeps the question and renders the normalized error.
    }
  };

  const handleGenerateSummary = async () => {
    if (!summaryCapability.available) return;
    try {
      await actions.generateSummary();
    } catch {
      // The panel owns the safe error state.
    }
  };

  const handleClose = () => {
    if (captureBusy) {
      setLeavePrompt(true);
      return;
    }
    actions.closeView();
  };

  const handleContinueAndLeave = () => {
    setLeavePrompt(false);
    actions.closeView();
  };

  const handleStopAndLeave = async () => {
    if (routeStatusLoading || routedStarting || routedStopping) return;
    if (routedActive) {
      await handleRoutedStop();
      return;
    }
    try {
      await actions.stopAndLeave();
      setLeavePrompt(false);
      actions.closeView();
    } catch {
      // Keep the dialog open and the capture surface reachable.
    }
  };

  const summaries = summaryState.data ?? {
    rows: [] as SummaryRow[],
    otherRecordings: 0,
    unattributable: 0,
    attributionComplete: true,
  };
  const summaryPresentation = getLiveSummaryPresentation(
    summaries,
    selection?.recordingId ?? null,
  );
  const currentSummaryRows = summaryPresentation.currentRows;
  const topicData = topic.status === "ready" ? topic.data : null;
  const talkMetrics = useMemo(
    () => computeTalkMetrics(segmentFeed.map((segment) => ({
      channel: segment.channel,
      startMs: segment.startMs,
      endMs: segment.endMs,
      textLength: countSpokenCharacters(segment.text),
    }))),
    [segmentFeed],
  );
  const micSharePercent = talkMetrics.micShare === null ? null : Math.round(talkMetrics.micShare * 100);
  const askData = ask.status === "ready" ? ask.data : null;
  const micOptions = captureDevices?.inputs ?? [];
  const systemOptions = captureDevices?.loopbackOutputs ?? [];
  const applicationOptions = captureDevices?.applications ?? [];
  const micSelectionUnavailable = Boolean(
    micDeviceId && !micOptions.some((device) => device.id === micDeviceId),
  );
  const systemSelectionUnavailable = Boolean(
    systemDeviceId && !systemOptions.some((device) => device.id === systemDeviceId),
  );
  const applicationSelectionUnavailable = applicationProcessId !== null && !applicationOptions.some(
    (application) => application.processId === applicationProcessId,
  );
  const applicationCaptureAvailable = captureDevices?.applicationCaptureAvailable ?? false;
  const meetLinkParse = parseMeetLink(captureSourceMode === "mic" || captureSourceMode === "routed" ? "" : meetLinkInput);
  const meetLinkInvalid = !meetLinkParse.ok && meetLinkParse.reason === "not_meet_link";
  const canStartSelectedSource = captureSourceMode !== "application" || (
    applicationCaptureAvailable && applicationProcessId !== null && !applicationSelectionUnavailable
  );
  const routeIdentityByPid = new Map<number, ApplicationIdentity>();
  for (const process of routeInventory?.processes ?? []) {
    const identity = knownObservation(process.identity);
    if (identity) routeIdentityByPid.set(process.pid, identity);
  }
  const routedApplicationOptions = applicationOptions.filter((application) => routeIdentityByPid.has(application.processId));
  const routedEndpointOptions = (routeInventory?.endpoints ?? []).filter((endpoint) => (
    knownObservation(endpoint.state) === "active"
  ));
  const routedInputOptions = (routeInventory?.inputs ?? []).filter((endpoint) => (
    knownObservation(endpoint.state) === "active"
  ));
  const routedMicrophoneUnavailable = Boolean(
    routedMicrophone.endpointId
      && !routedInputOptions.some((endpoint) => endpoint.id === routedMicrophone.endpointId),
  );
  const routeDefaultRoles: CaptureDefaultRoles | null = knownObservation(routeInventory?.defaults);
  const defaultEndpointIds = new Set(routeDefaultRoles ? Object.values(routeDefaultRoles) : []);
  const activeRoutePlan = routePlanForDrafts(routeDrafts, routeIdentityByPid, routedMicrophone);
  const activeRoutePlanKey = activeRoutePlan ? JSON.stringify(activeRoutePlan) : null;
  const routePlanIsValidated = Boolean(
    activeRoutePlanKey && routeValidation && routeValidationPlanKey === activeRoutePlanKey,
  );
  const canValidateRoute = Boolean(
    activeRoutePlan && !captureBusy && !routeInventoryLoading && !captureDevicesLoading && !routeValidationLoading,
  );
  const canStartRoutedCapture = Boolean(
    (projectId || ensureProject) && activeRoutePlan && routePlanIsValidated && !captureBusy && !routeValidationLoading,
  );
  const routeReadinessBySourceId = new Map<string, RouteReadiness>(
    (routeValidation?.routes ?? []).map((route): [string, RouteReadiness] => [route.sourceId, route.readiness]),
  );
  const routePlanKeyRef = useRef<string | null>(activeRoutePlanKey);
  routePlanKeyRef.current = activeRoutePlanKey;
  const routeCaptureBusy = routedActive || routedStarting || routedStopping;
  const headerPhaseLabel = routeCaptureBusy
    ? routedStatus ? routedPhaseLabel(routedStatus.phase) : "กำลังเริ่มบันทึกผ่านอุปกรณ์เฉพาะ"
    : routeStatusLoading
      ? "กำลังตรวจสถานะการบันทึก"
    : phase === "idle" && !capabilities.capture.available
      ? "เปิด FUNG Desktop เพื่อบันทึก"
      : PHASE_LABELS[phase] ?? "สถานะการบันทึก";
  const headerElapsedMs = routedStatus?.durationMs ?? elapsedMs;

  const invalidateRouteValidation = () => {
    setRouteValidation(null);
    setRouteValidationPlanKey(null);
    setRouteError(null);
    setRoutedCompletedMessage(null);
  };

  const updateRouteDraft = (
    index: number,
    patch: Partial<Pick<RoutedRouteDraft, "processId" | "endpointId" | "label">>,
  ) => {
    const current = routeDrafts[index];
    if (!current) return;
    const applicationChanged = Object.prototype.hasOwnProperty.call(patch, "processId")
      && patch.processId !== current.processId;
    const endpointChanged = Object.prototype.hasOwnProperty.call(patch, "endpointId")
      && patch.endpointId !== current.endpointId;
    let sourceId = current.sourceId;
    if (applicationChanged || endpointChanged) {
      try {
        sourceId = crypto.randomUUID();
      } catch {
        setRouteError("เบราว์เซอร์นี้สร้างรหัสเส้นทางแบบ UUID ไม่ได้");
        return;
      }
    }
    const selectedApplication = applicationChanged && patch.processId !== null && patch.processId !== undefined
      ? applicationOptions.find((application) => application.processId === patch.processId)
      : undefined;
    const defaultLabel = selectedApplication?.name.slice(0, 64) ?? "";
    setRouteDrafts((drafts) => drafts.map((draft, rowIndex) => {
      if (rowIndex !== index) return draft;
      const next = { ...draft, ...patch, sourceId };
      if (applicationChanged || endpointChanged) {
        next.restoreNote = null;
      }
      if (applicationChanged) {
        next.label = labelAfterAppChange(draft, defaultLabel);
      }
      if (patch.label !== undefined) {
        next.label = patch.label.slice(0, 64);
      }
      return next;
    }));
    invalidateRouteValidation();
  };

  const updateRoutedMicrophone = (endpointId: string) => {
    if (endpointId === routedMicrophone.endpointId) return;
    try {
      setRoutedMicrophone({
        endpointId,
        sourceId: endpointId ? crypto.randomUUID() : "",
      });
      setRoutedMicrophoneRestoreNote(null);
      invalidateRouteValidation();
    } catch {
      setRouteError("เบราว์เซอร์นี้สร้างรหัสไมโครโฟนแบบ UUID ไม่ได้");
    }
  };

  const addRouteDraft = () => {
    if (routeDrafts.length >= 2 || captureBusy) return;
    try {
      setRouteDrafts((drafts) => drafts.length < 2 ? [...drafts, createRoutedRouteDraft()] : drafts);
      invalidateRouteValidation();
    } catch {
      setRouteError("เบราว์เซอร์นี้สร้างรหัสเส้นทางแบบ UUID ไม่ได้");
    }
  };

  const retireSubmittedSourceIds = (plan: CaptureRoutePlan) => {
    let replacements: Map<string, string>;
    try {
      replacements = freshSourceIdsFor(plan);
    } catch {
      setRouteError("เบราว์เซอร์นี้สร้างรหัสเส้นทางแบบ UUID ไม่ได้");
      return;
    }
    setRouteDrafts((drafts) => drafts.map((draft) => withReplacedSourceId(draft, replacements)));
    setRoutedMicrophone((microphone) => withReplacedSourceId(microphone, replacements));
    // The validated plan named the spent ids; the next start validates fresh ones.
    setRouteValidation(null);
    setRouteValidationPlanKey(null);
  };

  const removeSecondRouteDraft = () => {
    if (routeDrafts.length !== 2 || captureBusy) return;
    setRouteDrafts((drafts) => drafts.slice(0, 1));
    invalidateRouteValidation();
  };

  const validateRoutePlan = async () => {
    if (!activeRoutePlan || !canValidateRoute || !activeRoutePlanKey) return;
    const plan = activeRoutePlan;
    const planKey = activeRoutePlanKey;
    setRouteValidation(null);
    setRouteValidationPlanKey(null);
    setRouteValidationLoading(true);
    setRouteError(null);
    try {
      const validated = await captureRouteValidate(plan);
      if (routePlanKeyRef.current !== planKey) return;
      setRouteValidation(validated);
      setRouteValidationPlanKey(planKey);
      // #129: remember only what passed validation.
      saveRoutedPlan(plan);
    } catch (error) {
      if (routePlanKeyRef.current === planKey) setRouteError(routeErrorText(error));
    } finally {
      setRouteValidationLoading(false);
    }
  };

  const startRoutedCapture = async () => {
    if (!activeRoutePlan || !canStartRoutedCapture) return;
    const plan = activeRoutePlan;
    let submitted = false;
    setRoutedStarting(true);
    setRouteError(null);
    setRoutedCompletedMessage(null);
    try {
      const closeAck = await (closeReviewPlayer ?? (async () => ({ closed: false })))();
      if (!closeAck.closed) {
        throw new Error("ปิดเครื่องเล่นเสียงก่อนเริ่มบันทึก");
      }
      const targetProjectId = projectId ?? (ensureProject ? await ensureProject() : null);
      if (!targetProjectId) {
        throw new Error("เลือกโครงการก่อนเริ่มบันทึก");
      }
      setRoutedSourceLabels(routePlanSourceLabels(plan));
      submitted = true;
      // #125: the routed transcript is decoded per chunk, so an unset
      // language is re-detected on every chunk of the microphone.
      const status = await captureRouteStart(
        targetProjectId,
        plan,
        language === "auto" ? undefined : language,
      );
      setRoutedStatus(status);
      setRoutedActive(true);
      setCaptureSourceMode("routed");
    } catch (error) {
      setRouteError(routeErrorText(error));
    } finally {
      if (submitted) retireSubmittedSourceIds(plan);
      setRoutedStarting(false);
    }
  };

  return (
    <div className="live-workspace">
      <header className="live-workspace__header">
        <div>
          <p className="live-workspace__eyebrow">พื้นที่ประชุมสด · Live Meeting</p>
          <h2 ref={headingRef} tabIndex={-1} id="live-workspace-title">
            บันทึกเสียงการประชุม
          </h2>
          <div className="live-workspace__status" role="status" aria-live="polite">
            <span className={"live-workspace__phase live-workspace__phase--" + (routeCaptureBusy ? "listening" : phase)}>
              {headerPhaseLabel}
            </span>
            {(running || stopPending || routeCaptureBusy) ? (
              <span className="live-workspace__elapsed">{formatClock(headerElapsedMs)}</span>
            ) : null}
          </div>
          {headerMeters.length > 0 ? (
            <ul className="live-workspace__header-meters" aria-label="ระดับเสียงที่กำลังรับ">
              {headerMeters.map(({ channel, label, view }) => (
                <LiveHeaderMeter key={channel} label={label} view={view} />
              ))}
            </ul>
          ) : null}
          {micCaptured && micSilent ? (
            <p className="live-workspace__device-issue" role="alert">
              ยังไม่ได้ยินเสียงจากไมค์ — ตรวจปุ่มปิดไมค์และอุปกรณ์ที่เลือก
            </p>
          ) : null}
        </div>
        <div className="live-workspace__header-actions">
          {(running || routedActive) ? (
            <button
              type="button"
              className="live-btn live-btn-danger"
              onClick={() => void handleStop()}
              disabled={stopPending || routedStopping}
            >
              หยุดบันทึก
            </button>
          ) : null}
          <button type="button" className="live-btn" onClick={handleClose}>
            กลับไปหน้าหลัก
          </button>
        </div>
      </header>

      {latestError ? (
        <div className="live-workspace__error" role="alert">
          {describeError(latestError)}
        </div>
      ) : null}

      <div className="live-workspace__tabs" role="tablist" aria-label="พื้นที่ประชุมสด">
        <button
          id="live-tab-capture"
          type="button"
          role="tab"
          aria-selected={activeTab === "capture"}
          aria-controls="live-panel-capture"
          tabIndex={activeTab === "capture" ? 0 : -1}
          className={`live-workspace__tab${activeTab === "capture" ? " is-active" : ""}`}
          onKeyDown={(event) => handleTabKeyDown(event, "capture")}
          onClick={() => setActiveTab("capture")}
        >
          ตั้งค่าบันทึก
        </button>
        <button
          id="live-tab-transcript"
          type="button"
          role="tab"
          aria-selected={activeTab === "transcript"}
          aria-controls="live-panel-transcript"
          tabIndex={activeTab === "transcript" ? 0 : -1}
          className={`live-workspace__tab${activeTab === "transcript" ? " is-active" : ""}`}
          onKeyDown={(event) => handleTabKeyDown(event, "transcript")}
          onClick={() => setActiveTab("transcript")}
        >
          ข้อความ <span>{segmentFeed.length}</span>
        </button>
        <button
          id="live-tab-insights"
          type="button"
          role="tab"
          aria-selected={activeTab === "insights"}
          aria-controls="live-panel-insights"
          tabIndex={activeTab === "insights" ? 0 : -1}
          className={`live-workspace__tab${activeTab === "insights" ? " is-active" : ""}`}
          onKeyDown={(event) => handleTabKeyDown(event, "insights")}
          onClick={() => setActiveTab("insights")}
        >
          ข้อมูลและถาม
        </button>
      </div>

      <section
        id="live-panel-capture"
        className="live-workspace__capture-card live-workspace__tab-panel"
        role="tabpanel"
        aria-labelledby="live-tab-capture"
        tabIndex={0}
        hidden={activeTab !== "capture"}
      >
        <div>
          <p className="live-workspace__eyebrow">การบันทึกในเครื่อง</p>
          <h3 id="live-capture-title">
            {routeCaptureBusy ? "กำลังบันทึกผ่านอุปกรณ์เฉพาะ" : running ? "กำลังเก็บเสียงอย่างต่อเนื่อง" : "เริ่มการบันทึกเมื่อพร้อม"}
          </h3>
          <p className="live-workspace__copy">
            เสียงถูกบันทึกและประมวลผลในเครื่องนี้เท่านั้น โปรดแจ้งผู้ร่วมประชุมก่อนเริ่มอัด
          </p>
        </div>
        <div className="live-workspace__capture-controls">
          {!captureBusy ? (
            <>
              <label className="live-workspace__check">
                <input
                  type="checkbox"
                  checked={privacyAcknowledged}
                  onChange={(event) => setPrivacyAcknowledged(event.target.checked)}
                />
                <span>ฉันจะแจ้งผู้ร่วมประชุมก่อนบันทึกเสียง</span>
              </label>
              <div className="live-workspace__device-routing" aria-label="เลือกแหล่งเสียง">
                <div className="live-workspace__device-routing-header">
                  <span>เสียงที่บันทึก</span>
                  <button
                    type="button"
                    className="live-btn live-btn-subtle"
                    onClick={() => void (captureSourceMode === "routed" ? refreshRoutedInventories() : refreshCaptureDevices())}
                    disabled={captureDevicesLoading || routeInventoryLoading || captureBusy}
                  >
                    {captureDevicesLoading || routeInventoryLoading
                      ? "กำลังอ่านรายการ…"
                      : captureSourceMode === "routed" ? "รีเฟรช" : "รีเฟรชอุปกรณ์"}
                  </button>
                </div>
                <div className="live-workspace__source-tabs" role="tablist" aria-label="เลือกช่องเสียงเพิ่มเติม">
                  <button
                    id="live-source-tab-mic"
                    type="button"
                    role="tab"
                    aria-selected={captureSourceMode === "mic"}
                    aria-controls="live-source-route-options"
                    tabIndex={captureSourceMode === "mic" ? 0 : -1}
                    className={captureSourceMode === "mic" ? "is-active" : ""}
                    disabled={captureBusy}
                    onKeyDown={(event) => handleSourceTabKeyDown(event, "mic")}
                    onClick={() => selectCaptureSourceMode("mic")}
                  >ไมค์อย่างเดียว</button>
                  <button
                    id="live-source-tab-system"
                    type="button"
                    role="tab"
                    aria-selected={captureSourceMode === "system"}
                    aria-controls="live-source-route-options"
                    tabIndex={captureSourceMode === "system" ? 0 : -1}
                    className={captureSourceMode === "system" ? "is-active" : ""}
                    disabled={captureBusy}
                    onKeyDown={(event) => handleSourceTabKeyDown(event, "system")}
                    onClick={() => selectCaptureSourceMode("system")}
                  >เสียงระบบ</button>
                  <button
                    id="live-source-tab-application"
                    type="button"
                    role="tab"
                    aria-selected={captureSourceMode === "application"}
                    aria-controls="live-source-route-options"
                    tabIndex={captureSourceMode === "application" ? 0 : -1}
                    className={captureSourceMode === "application" ? "is-active" : ""}
                    disabled={captureBusy}
                    onKeyDown={(event) => handleSourceTabKeyDown(event, "application")}
                    onClick={() => selectCaptureSourceMode("application")}
                  >เลือกรายแอป (ทดลอง)</button>
                  <button
                    id="live-source-tab-routed"
                    type="button"
                    role="tab"
                    aria-selected={captureSourceMode === "routed"}
                    aria-controls="live-source-route-options"
                    tabIndex={captureSourceMode === "routed" ? 0 : -1}
                    className={captureSourceMode === "routed" ? "is-active" : ""}
                    disabled={captureBusy}
                    onKeyDown={(event) => handleSourceTabKeyDown(event, "routed")}
                    onClick={() => selectCaptureSourceMode("routed")}
                  >อุปกรณ์เฉพาะต่อแอป</button>
                </div>
                {captureSourceMode !== "routed" ? <label className="live-workspace__field live-workspace__field--stacked">
                  <span>ไมโครโฟน</span>
                  <select
                    aria-label="อุปกรณ์ไมโครโฟน"
                    value={micDeviceId}
                    onChange={(event) => setMicDeviceId(event.target.value)}
                    disabled={captureDevicesLoading}
                  >
                    <option value="">ค่าเริ่มต้นระบบ</option>
                    {micSelectionUnavailable ? (
                      <option value={micDeviceId}>อุปกรณ์เดิม — ไม่พร้อมใช้งาน</option>
                    ) : null}
                    {micOptions.map((device) => (
                      <option key={device.id} value={device.id} disabled={!device.available}>
                        {device.name}{device.isDefault ? " · ค่าเริ่มต้น" : ""}
                      </option>
                    ))}
                  </select>
                </label> : null}
                {captureSourceMode === "system" || captureSourceMode === "application" ? (
                  <label className="live-workspace__field live-workspace__field--stacked">
                    <span>ลิงก์ Google Meet (ไม่บังคับ)</span>
                    <input
                      type="text"
                      inputMode="url"
                      aria-label="ลิงก์ Google Meet"
                      aria-invalid={meetLinkInvalid}
                      placeholder="meet.google.com/abc-defg-hij"
                      value={meetLinkInput}
                      onChange={(event) => setMeetLinkInput(event.target.value)}
                      disabled={captureBusy}
                    />
                    <small className={meetLinkInvalid ? "live-workspace__error" : "live-workspace__muted"}>
                      {meetLinkInvalid
                        ? "ลิงก์ไม่ถูกต้อง — ต้องเป็นรูปแบบ meet.google.com/xxx-xxxx-xxx"
                        : "ใช้ระบุที่มาของการบันทึกเท่านั้น FUNG ไม่เข้าร่วมและไม่เชื่อมต่อกับลิงก์นี้"}
                    </small>
                  </label>
                ) : null}
                <div
                  id="live-source-route-options"
                  role="tabpanel"
                  aria-labelledby={`live-source-tab-${captureSourceMode}`}
                >
                {captureSourceMode === "mic" ? (
                  <p className="live-workspace__muted">บันทึกเสียงจากไมโครโฟนที่เลือกเท่านั้น</p>
                ) : null}
                {captureSourceMode === "system" ? (
                  <label className="live-workspace__field live-workspace__field--stacked">
                    <span>อุปกรณ์เสียงระบบ</span>
                    <select
                      aria-label="อุปกรณ์เสียงระบบ"
                      value={systemDeviceId}
                      onChange={(event) => setSystemDeviceId(event.target.value)}
                      disabled={captureDevicesLoading}
                    >
                      <option value="">ค่าเริ่มต้นระบบ</option>
                      {systemSelectionUnavailable ? (
                        <option value={systemDeviceId}>อุปกรณ์เดิม — ไม่พร้อมใช้งาน</option>
                      ) : null}
                      {systemOptions.map((device) => (
                        <option key={device.id} value={device.id} disabled={!device.available}>
                          {device.name}{device.isDefault ? " · ค่าเริ่มต้น" : ""}
                        </option>
                      ))}
                    </select>
                  </label>
                ) : null}
                </div>
                {captureSourceMode === "application" ? (
                  <label className="live-workspace__field live-workspace__field--stacked">
                    <span>แอปที่กำลังส่งเสียง</span>
                    <select
                      aria-label="แอปที่กำลังส่งเสียง"
                      value={applicationProcessId === null ? "" : String(applicationProcessId)}
                      onChange={(event) => setApplicationProcessId(event.target.value ? Number(event.target.value) : null)}
                      disabled={!applicationCaptureAvailable || captureDevicesLoading || captureBusy}
                    >
                      <option value="">เลือกแอปที่กำลังส่งเสียง</option>
                      {applicationSelectionUnavailable ? (
                        <option value={String(applicationProcessId)}>แอปเดิม — ไม่ได้ส่งเสียงแล้ว</option>
                      ) : null}
                      {applicationOptions.map((application) => (
                        <option key={application.processId} value={String(application.processId)}>
                          {application.name} · PID {application.processId}
                        </option>
                      ))}
                    </select>
                    {applicationCaptureAvailable && !captureDevices?.applicationCaptureIssue && applicationOptions.length === 0 ? (
                      <span className="live-workspace__muted">ไม่พบแอปที่กำลังส่งเสียง · รีเฟรชรายการหลังเปิดเสียง</span>
                    ) : null}
                    {captureDevices?.applicationCaptureIssue ? (
                      <span className="live-workspace__device-issue" role="status">
                        {captureDevices.applicationCaptureIssue}
                      </span>
                    ) : null}
                  </label>
                ) : null}
                {captureSourceMode === "routed" ? (
                  <div className="live-workspace__routed-setup">
                    <p className="live-workspace__muted">
                      บันทึกเสียงของแอปผ่านอุปกรณ์เสียงที่แยกไว้ให้แอปนั้นโดยเฉพาะ ตั้งค่าใน Windows: การตั้งค่า &gt; ระบบ &gt; เสียง &gt; Volume mixer แล้วเลือกอุปกรณ์เอาต์พุตของแอปเป็นอุปกรณ์ที่เลือกด้านล่าง เสียงทุกอย่างที่ออกอุปกรณ์นั้นจะถูกบันทึก ไมโครโฟนจะบันทึกแยกเมื่อเลือกอุปกรณ์ด้านล่าง
                    </p>
                    {routeInventoryLoading ? (
                      <p className="live-workspace__muted" role="status">กำลังอ่านรายการแอปและอุปกรณ์เสียง…</p>
                    ) : null}
                    {routeInventoryError ? (
                      <p className="live-workspace__device-issue" role="alert">{routeInventoryError}</p>
                    ) : null}
                    {routeInventory?.errors.map((error, index) => (
                      <p key={`route-inventory-error-${index}`} className="live-workspace__device-issue" role="alert">
                        {error}
                      </p>
                    ))}
                    {routeInventory?.inputErrors.map((error, index) => (
                      <p key={`route-input-inventory-error-${index}`} className="live-workspace__device-issue" role="alert">
                        {error}
                      </p>
                    ))}
                    <label className="live-workspace__field live-workspace__field--stacked">
                      <span>ไมโครโฟน</span>
                      <select
                        aria-label="ไมโครโฟน"
                        value={routedMicrophone.endpointId}
                        disabled={routeInventoryLoading || captureBusy || routeValidationLoading}
                        onChange={(event) => updateRoutedMicrophone(event.target.value)}
                      >
                        <option value="">ไม่บันทึกไมโครโฟน</option>
                        {routedMicrophoneUnavailable ? (
                          <option value={routedMicrophone.endpointId} disabled>ไมโครโฟนเดิม — ไม่พร้อมใช้งาน</option>
                        ) : null}
                        {routedInputOptions.map((endpoint) => (
                          <option key={endpoint.id} value={endpoint.id}>
                            {knownObservation(endpoint.name) ?? endpoint.id}
                          </option>
                        ))}
                      </select>
                    </label>
                    {routedMicrophoneRestoreNote ? (
                      <p className="live-workspace__device-issue" role="status">{routedMicrophoneRestoreNote}</p>
                    ) : null}
                    {routedPlanRestored && !routePlanIsValidated ? (
                      <p className="live-workspace__muted" role="status">
                        นำเส้นทางล่าสุดกลับมาแล้ว · ตรวจเส้นทางอีกครั้งก่อนเริ่มบันทึก
                      </p>
                    ) : null}
                    {routeDrafts.map((draft, index) => {
                      const otherEndpointIds = new Set(routeDrafts
                        .filter((_, rowIndex) => rowIndex !== index)
                        .map((row) => row.endpointId)
                        .filter(Boolean));
                      const selectedAppUnavailable = draft.processId !== null
                        && !routedApplicationOptions.some((application) => application.processId === draft.processId);
                      const selectedEndpointUnavailable = Boolean(draft.endpointId)
                        && !routedEndpointOptions.some((endpoint) => endpoint.id === draft.endpointId);
                      const rowDisabled = captureBusy || routedStarting || routedStopping || routeValidationLoading;
                      return (
                        <div className="live-workspace__route-row" key={`route-${index}`}>
                          <div className="live-workspace__route-row-heading">
                            <strong>เส้นทาง {index + 1}</strong>
                            {index === 1 ? (
                              <button
                                type="button"
                                className="live-btn live-btn-subtle"
                                aria-label="ลบเส้นทาง 2"
                                disabled={rowDisabled}
                                onClick={removeSecondRouteDraft}
                              >ลบเส้นทาง</button>
                            ) : null}
                          </div>
                          {draft.restoreNote ? (
                            <p className="live-workspace__device-issue" role="status">{draft.restoreNote}</p>
                          ) : null}
                          <label className="live-workspace__field live-workspace__field--stacked">
                            <span>แอป</span>
                            <select
                              aria-label={`แอปของเส้นทาง ${index + 1}`}
                              value={draft.processId === null ? "" : String(draft.processId)}
                              disabled={rowDisabled || routeInventoryLoading}
                              onChange={(event) => updateRouteDraft(index, {
                                processId: event.target.value ? Number(event.target.value) : null,
                              })}
                            >
                              <option value="">เลือกแอปที่กำลังส่งเสียง</option>
                              {selectedAppUnavailable ? (
                                <option value={String(draft.processId)} disabled>แอปเดิม PID {draft.processId} — ยืนยันตัวตนไม่ได้</option>
                              ) : null}
                              {routedApplicationOptions.map((application) => (
                                <option key={application.processId} value={String(application.processId)}>
                                  {application.name} · PID {application.processId}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label className="live-workspace__field live-workspace__field--stacked">
                            <span>อุปกรณ์เสียงปลายทาง</span>
                            <select
                              aria-label={`อุปกรณ์เสียงของเส้นทาง ${index + 1}`}
                              value={draft.endpointId}
                              disabled={rowDisabled || routeInventoryLoading}
                              onChange={(event) => updateRouteDraft(index, { endpointId: event.target.value })}
                            >
                              <option value="">เลือกอุปกรณ์เสียง</option>
                              {selectedEndpointUnavailable ? (
                                <option value={draft.endpointId} disabled>อุปกรณ์เดิม — ไม่พร้อมใช้งาน</option>
                              ) : null}
                              {routedEndpointOptions.map((endpoint) => {
                                const isDefault = defaultEndpointIds.has(endpoint.id);
                                const usedInOtherRoute = otherEndpointIds.has(endpoint.id);
                                const endpointName = knownObservation(endpoint.name) ?? endpoint.id;
                                return (
                                  <option
                                    key={endpoint.id}
                                    value={endpoint.id}
                                    disabled={isDefault || usedInOtherRoute}
                                  >
                                    {endpointName}
                                    {isDefault ? " · อุปกรณ์เริ่มต้นของระบบ" : usedInOtherRoute ? " · เลือกแล้วในเส้นทางอื่น" : ""}
                                  </option>
                                );
                              })}
                            </select>
                          </label>
                          <label className="live-workspace__field live-workspace__field--stacked">
                            <span>ชื่อแหล่งเสียง</span>
                            <input
                              type="text"
                              aria-label={`ชื่อแหล่งเสียงของเส้นทาง ${index + 1}`}
                              value={draft.label}
                              maxLength={64}
                              disabled={rowDisabled}
                              onChange={(event) => updateRouteDraft(index, { label: event.target.value })}
                            />
                          </label>
                          {routePlanIsValidated ? (
                            <p className="live-workspace__muted" role="status">
                              {routeReadinessBySourceId.get(draft.sourceId) === "waitingForTarget"
                                ? "รอให้แอปเริ่มเล่นเสียงผ่านอุปกรณ์นี้"
                                : routeReadinessBySourceId.get(draft.sourceId) === "armed"
                                  ? "พร้อมบันทึก"
                                  : "ยังไม่มีสถานะเส้นทาง"}
                            </p>
                          ) : null}
                        </div>
                      );
                    })}
                    {routeDrafts.length < 2 ? (
                      <button
                        type="button"
                        className="live-btn live-btn-subtle"
                        disabled={captureBusy || routedStarting || routedStopping || routeValidationLoading}
                        onClick={addRouteDraft}
                      >เพิ่มเส้นทาง</button>
                    ) : null}
                    {routeDrafts.some((draft) => !draft.processId || !draft.endpointId || !draft.label.trim()) ? (
                      <p className="live-workspace__disabled-reason">เลือกแอป อุปกรณ์เสียง และชื่อแหล่งเสียงให้ครบก่อนตรวจเส้นทาง</p>
                    ) : null}
                    {!projectId ? ensureProject ? (
                      <p className="live-workspace__muted" role="status">
                        ยังไม่ได้เลือกโครงการ — จะสร้างโครงการใหม่ให้เมื่อเริ่มบันทึก
                      </p>
                    ) : (
                      <p className="live-workspace__disabled-reason">เลือกโครงการก่อนเริ่มบันทึก</p>
                    ) : null}
                  </div>
                ) : null}
                {captureDevicesError ? (
                  <p className="live-workspace__device-issue" role="alert">{captureDevicesError}</p>
                ) : null}
                {captureDevices?.issue ? (
                  <p className="live-workspace__device-issue" role="status">{captureDevices.issue}</p>
                ) : null}
              </div>
              <label className="live-workspace__field">
                <span>ภาษา</span>
                <select
                  value={language}
                  disabled={captureSourceMode === "routed" && routeCaptureBusy}
                  onChange={(event) => {
                    setLanguage(event.target.value);
                    saveLiveLanguage(event.target.value);
                  }}
                >
                  <option value="auto">ตรวจอัตโนมัติ</option>
                  <option value="th">ไทย</option>
                  <option value="en">อังกฤษ</option>
                </select>
              </label>
              {liveModelNotice(asrModels, language) ? (
                <p className="live-workspace__device-issue" role="status" id="live-model-notice">
                  {liveModelNotice(asrModels, language)}
                </p>
              ) : null}
              {captureSourceMode !== "routed" ? (
                <>
                  <label className="live-workspace__field">
                    <span>รูปแบบ transcript สด</span>
                    <select
                      value={transcriptProfile}
                      onChange={(event) => setTranscriptProfile(event.target.value as "chunked" | "revisioned")}
                    >
                      <option value="chunked">ช่วงเสียงเดิม (เสถียร)</option>
                      <option value="revisioned">แสดงข้อความระหว่างพูด (revisioned)</option>
                    </select>
                  </label>
                  {transcriptProfile === "revisioned" ? (
                    <p className="live-workspace__device-issue" role="note">
                      ข้อความระหว่างพูดอาจเปลี่ยนได้ · ข้อความยืนยันจะแสดงหลังบันทึกสำเร็จ
                    </p>
                  ) : null}
                  {captureSourceMode === "application" ? (
                    <p className="live-workspace__experimental-note" role="note">
                      โหมดทดลอง: เสียงอาจขาดหายช่วงสั้น ๆ เมื่อแอปที่เลือกหยุดหรือเริ่มเล่นเสียงใหม่ สำหรับงานสำคัญให้ใช้โหมด "อุปกรณ์เฉพาะต่อแอป"
                    </p>
                  ) : null}
                  <button
                    type="button"
                    className="live-btn live-btn-primary"
                    disabled={captureBusy || meetLinkInvalid || !privacyAcknowledged || !captureCapability.available || !canStartSelectedSource}
                    onClick={() => void handleStart()}
                  >
                    ● เริ่มประชุม
                  </button>
                  {!canStartSelectedSource && captureSourceMode === "application" ? (
                    <p className="live-workspace__disabled-reason">เลือกแอปที่กำลังส่งเสียงและรองรับการจับเสียงรายแอปก่อนเริ่ม</p>
                  ) : null}
                  {meetLinkInvalid ? (
                    <p className="live-workspace__disabled-reason" id="live-start-blocked-meet">
                      แก้ลิงก์ Google Meet ให้ถูกรูปแบบ หรือเว้นช่องไว้ให้ว่าง ก่อนเริ่มประชุม
                    </p>
                  ) : null}
                  {!privacyAcknowledged ? (
                    <p className="live-workspace__disabled-reason">ติ๊กยืนยันว่าจะแจ้งผู้ร่วมประชุมก่อนบันทึกเสียง แล้วจึงเริ่มได้</p>
                  ) : null}
                  <CapabilityNotice capability={captureCapability}>
                    เริ่มบันทึกไม่ได้ในสถานะนี้
                  </CapabilityNotice>
                </>
              ) : (
                <>
                  <button
                    type="button"
                    className="live-btn"
                    disabled={!canValidateRoute}
                    onClick={() => void validateRoutePlan()}
                  >
                    {routeValidationLoading ? "กำลังตรวจเส้นทาง…" : "ตรวจเส้นทาง"}
                  </button>
                  {routePlanIsValidated ? (
                    <p className="live-workspace__muted" role="status">ตรวจเส้นทางสำเร็จ · ตรวจใหม่หากแก้ไขรายการนี้</p>
                  ) : null}
                  {routeError ? (
                    <p className="live-workspace__device-issue" role="alert">{routeError}</p>
                  ) : null}
                  {routedCompletedMessage ? (
                    <p className="live-workspace__notice" role="status">{routedCompletedMessage}</p>
                  ) : null}
                  {routedStatus && !routeCaptureBusy ? (
                    <RoutedCaptureStatusView status={routedStatus} drafts={routeDrafts} labels={routedSourceLabels} levels={routedLevels} now={routedLevelNow} />
                  ) : null}
                  <button
                    type="button"
                    className="live-btn live-btn-primary"
                    disabled={!privacyAcknowledged || !canStartRoutedCapture || routedStarting}
                    onClick={() => void startRoutedCapture()}
                  >
                    {routedStarting ? "กำลังเริ่มบันทึก…" : "● เริ่มบันทึก"}
                  </button>
                  {!privacyAcknowledged ? (
                    <p className="live-workspace__disabled-reason">ต้องยืนยันการแจ้งผู้ร่วมประชุมก่อนเริ่ม</p>
                  ) : null}
                  {!activeRoutePlan ? (
                    <p className="live-workspace__disabled-reason">เลือกแอป อุปกรณ์เสียง และชื่อแหล่งเสียงให้ครบก่อนเริ่ม</p>
                  ) : null}
                  {!routePlanIsValidated ? (
                    <p className="live-workspace__disabled-reason">ตรวจเส้นทางและยืนยันสถานะปัจจุบันก่อนเริ่มบันทึก</p>
                  ) : null}
                </>
              )}
            </>
          ) : (
            <div className="live-workspace__capture-monitor" aria-label="เสียงที่กำลังบันทึก">
              {routeCaptureBusy && routedStatus ? (
                <RoutedCaptureStatusView status={routedStatus} drafts={routeDrafts} labels={routedSourceLabels} levels={routedLevels} now={routedLevelNow} />
              ) : routeStatusLoading ? (
                <p className="live-workspace__muted" role="status">กำลังตรวจสถานะการบันทึกผ่านอุปกรณ์เฉพาะ…</p>
              ) : routedStarting ? (
                <p className="live-workspace__muted" role="status">กำลังเริ่มบันทึกผ่านอุปกรณ์เฉพาะ…</p>
              ) : (
                <>
                  <LiveChannelWaveform label="ไมโครโฟน" sample={liveAudioLevels.mic} history={waveformHistory.mic} />
                  {devices.system ? (
                    <LiveChannelWaveform
                      label={`เสียงที่เลือก · ${devices.system}`}
                      sample={liveAudioLevels.system}
                      history={waveformHistory.system}
                    />
                  ) : null}
                  <div className="live-workspace__device-list" aria-label="อุปกรณ์ที่ใช้บันทึก">
                    <span>ไมค์: {devices.mic ?? "กำลังตรวจสอบ"}</span>
                    <span>ระบบ: {devices.system ?? "ไม่ได้จับเสียงระบบ"}</span>
                  </div>
                </>
              )}
            </div>
          )}
        </div>
      </section>

      <div
        id="live-panel-transcript"
        className="live-workspace__tab-panel live-workspace__tab-panel--transcript"
        role="tabpanel"
        aria-labelledby="live-tab-transcript"
        tabIndex={0}
        hidden={activeTab !== "transcript"}
      >
        <section className="live-workspace__transcript" aria-labelledby="live-transcript-title">
          <div className="live-workspace__section-heading">
            <div>
              <p className="live-workspace__eyebrow">หลักฐานเสียง</p>
              <h3 id="live-transcript-title">ข้อความที่ยืนยันแล้ว</h3>
            </div>
            <span className="live-workspace__count">{segmentFeed.length} รายการ</span>
          </div>
          {transcriptIncomplete ? (
            <p className="live-workspace__notice" role="status">
              ข้อความสดบางส่วนมาเร็วเกินขอบเขตที่เก็บไว้ — ข้อมูลที่แสดงอาจไม่ครบ
            </p>
          ) : null}
          {activeMeetUrl ? (
            <p className="live-workspace__muted" data-testid="live-meet-badge">Google Meet · {activeMeetUrl}</p>
          ) : null}
          <div
            className="live-workspace__feed"
            ref={feedRef}
            onScroll={handleFeedScroll}
            aria-busy={transcriptLoading}
            aria-live="polite"
          >
            {transcriptLoading ? (
              <p className="live-workspace__empty">กำลังอ่านข้อความที่บันทึกไว้...</p>
            ) : segmentFeed.length === 0 ? (
              <p className="live-workspace__empty">
                {running ? "ยังไม่มีข้อความที่ยืนยันจากเสียงในขณะนี้" : "ยังไม่มีข้อความของการบันทึกนี้"}
              </p>
            ) : (
              segmentFeed.map((segment: LiveSegmentEvent) => (
                <article
                  key={segment.recordingId + ":" + segment.segmentId}
                  className="live-workspace__segment"
                >
                  <div className="live-workspace__segment-meta">
                    <span>{formatClock(segment.startMs)} · {channelLabelForMeeting(segment.channel, activeMeetUrl !== null) ?? channelLabel(segment.channel)}</span>
                    <span>{segment.speaker || "ไม่ระบุชื่อ"}</span>
                  </div>
                  <p>{segment.text}</p>
                </article>
              ))
            )}
          </div>
          {showReturnToLatest ? (
            <button type="button" className="live-btn live-workspace__return" onClick={returnToLatest}>
              กลับไปข้อความล่าสุด
            </button>
          ) : null}
        </section>
      </div>

      <div
        id="live-panel-insights"
        className="live-workspace__tab-panel live-workspace__tab-panel--insights"
        role="tabpanel"
        aria-labelledby="live-tab-insights"
        tabIndex={0}
        hidden={activeTab !== "insights"}
      >
        <aside className="live-workspace__side" aria-label="ข้อมูลเสริมของการประชุม">
          <section className="live-workspace__card" aria-labelledby="live-topic-title" aria-busy={topic.status === "loading"}>
            <div className="live-workspace__section-heading">
              <div>
                <p className="live-workspace__eyebrow">ข้อมูลชั่วคราว</p>
                <h3 id="live-topic-title">ตอนนี้กำลังคุยเรื่อง</h3>
              </div>
            </div>
            {topic.status === "error" && topic.error ? (
              <p className="live-workspace__error-text">{describeError(topic.error)}</p>
            ) : topic.status === "loading" ? (
              <p className="live-workspace__empty">กำลังรอข้อมูลสด...</p>
            ) : topicData ? (
              <>
                <p className="live-workspace__topic">{topicData.topic}</p>
                {topicData.openPoints.length > 0 ? (
                  <>
                    <h4>ประเด็นค้าง</h4>
                    <ul>
                      {topicData.openPoints.map((point, index) => <li key={"open-" + String(index)}>{point}</li>)}
                    </ul>
                  </>
                ) : null}
                {topicData.actionItems.length > 0 ? (
                  <>
                    <h4>งานที่พูดถึง</h4>
                    <ul>
                      {topicData.actionItems.map((item, index) => <li key={"action-" + String(index)}>{item}</li>)}
                    </ul>
                  </>
                ) : null}
                <p className="live-workspace__muted">โมเดล: {topicData.model} · ข้อมูลนี้ไม่ถูกเก็บเป็นประวัติ</p>
              </>
            ) : (
              <p className="live-workspace__empty">รอข้อมูลสด — หัวข้อเป็นข้อมูลชั่วคราว ไม่ถูกสร้างย้อนหลัง</p>
            )}
          </section>

          <section className="live-workspace__card" aria-labelledby="live-talk-title">
            <div className="live-workspace__section-heading">
              <div>
                <p className="live-workspace__eyebrow">คำนวณจากเวลาของข้อความถอดเสียง</p>
                <h3 id="live-talk-title">สัดส่วนเวลาพูดตามช่องเสียง</h3>
              </div>
            </div>
            {talkMetrics.evidence.unknownChannelCount > 0 ? (
              <p className="live-workspace__empty">
                มี {talkMetrics.evidence.unknownChannelCount} ข้อความที่ไม่ระบุช่องเสียง (เช่น หลังแยกผู้พูด
                หรือบันทึกผ่านอุปกรณ์เฉพาะ) จึงไม่แสดงสัดส่วน เพราะตัวเลขจากข้อความที่เหลือจะไม่ตรงกับทั้งการประชุม
              </p>
            ) : micSharePercent === null ? (
              <p className="live-workspace__empty">ยังไม่มีข้อความจากไมโครโฟนหรือเสียงระบบให้คำนวณ</p>
            ) : (
              <>
                <div
                  className="live-workspace__talk-bar"
                  role="img"
                  aria-label={"ไมโครโฟน " + String(micSharePercent) + "% เสียงระบบ " + String(100 - micSharePercent) + "%"}
                >
                  <span className="live-workspace__talk-bar-mic" style={{ width: String(micSharePercent) + "%" }} />
                </div>
                <dl className="live-workspace__talk-facts">
                  <div>
                    <dt>ไมโครโฟน</dt>
                    <dd>{micSharePercent}% · {formatClock(talkMetrics.mic.talkMs)}</dd>
                  </div>
                  <div>
                    <dt>เสียงระบบ</dt>
                    <dd>{100 - micSharePercent}% · {formatClock(talkMetrics.system.talkMs)}</dd>
                  </div>
                  <div>
                    <dt>ช่วงพูดต่อเนื่องนานสุด</dt>
                    <dd>
                      ไมโครโฟน {formatClock(talkMetrics.mic.longestStretchMs)} · เสียงระบบ {formatClock(talkMetrics.system.longestStretchMs)}
                    </dd>
                  </div>
                  <div>
                    <dt>ข้อความที่เริ่มขณะอีกช่องยังไม่จบ</dt>
                    <dd>{talkMetrics.overlapCount} ครั้ง</dd>
                  </div>
                  <div>
                    <dt>อัตราการพูด (ตัวอักษรต่อนาทีของเวลาพูด)</dt>
                    <dd>
                      ไมโครโฟน {formatRate(talkMetrics.mic.charsPerMinute)} · เสียงระบบ {formatRate(talkMetrics.system.charsPerMinute)}
                    </dd>
                  </div>
                  <div>
                    <dt>ช่วงที่ไม่มีข้อความถอดเสียง</dt>
                    <dd>
                      {formatClock(talkMetrics.silence.totalMs)}
                      {talkMetrics.silence.share === null ? "" : " (" + String(Math.round(talkMetrics.silence.share * 100)) + "%)"}
                      {" · นานสุด " + formatClock(talkMetrics.silence.longestGapMs)}
                    </dd>
                  </div>
                </dl>
                <p className="live-workspace__muted">
                  สูตร {talkMetrics.formulaVersion} · จาก {talkMetrics.evidence.segmentCount} ข้อความ
                  {talkMetrics.evidence.firstStartMs !== null && talkMetrics.evidence.lastEndMs !== null
                    ? " ช่วง " + formatClock(talkMetrics.evidence.firstStartMs) + "–" + formatClock(talkMetrics.evidence.lastEndMs)
                    : ""}
                  {talkMetrics.evidence.ignoredSegmentCount > 0
                    ? " · ไม่นับ " + String(talkMetrics.evidence.ignoredSegmentCount) + " ข้อความที่ไม่มีช่วงเวลาที่ใช้ได้"
                    : ""}
                </p>
                <p className="live-workspace__muted">
                  เป็นค่าประมาณตามช่องเสียง ไม่ใช่ตัวบุคคล และไม่ใช่การประเมินผู้พูด — ไมโครโฟนอาจรับเสียงจากลำโพงได้
                  อัตราการพูดนับตัวอักษรไม่ใช่คำ จึงเทียบได้เฉพาะระหว่างสองช่องของการบันทึกเดียวกัน
                  ช่วงที่ไม่มีข้อความแยกไม่ออกว่าเงียบจริงหรือระบบถอดเสียงไม่ได้ยิน
                </p>
              </>
            )}
          </section>

          <section className="live-workspace__card" aria-labelledby="live-ask-title" aria-busy={ask.status === "loading"}>
            <div className="live-workspace__section-heading">
              <div>
                <p className="live-workspace__eyebrow">ถามจากหลักฐานเดียวกัน</p>
                <h3 id="live-ask-title">ถามเฉพาะการบันทึกนี้</h3>
              </div>
            </div>
            <p id="live-ask-help" className="live-workspace__scope-note">
              ใช้เฉพาะบทถอดเสียงที่บันทึกไว้ของรายการนี้ กราฟและบริบทสดไม่รวมอยู่ในการถาม
            </p>
            <label className="live-workspace__sr-only" htmlFor="live-recording-question">
              คำถามเกี่ยวกับการบันทึกนี้
            </label>
            <textarea
              id="live-recording-question"
              value={question}
              rows={3}
              maxLength={4000}
              placeholder="เช่น ใครรับผิดชอบขั้นตอนถัดไป"
              aria-describedby="live-ask-help"
              onChange={(event) => setQuestion(event.target.value)}
            />
            <div className="live-workspace__ask-actions">
              <span className="live-workspace__muted">{question.length}/4000</span>
              <button
                type="button"
                className="live-btn"
                disabled={!hasSelection || !askCapability.available || ask.status === "loading" || question.trim().length === 0}
                onClick={() => void handleAsk()}
              >
                {ask.status === "loading" ? "กำลังค้น..." : "ถาม"}
              </button>
            </div>
            <CapabilityNotice capability={askCapability}>
              เลือกการบันทึกที่กำลังทำงานก่อนถาม
            </CapabilityNotice>
            {ask.status === "error" && ask.error ? (
              <p className="live-workspace__error-text" role="alert">{describeError(ask.error)}</p>
            ) : null}
            {askData ? (
              <div className="live-workspace__answer">
                {askData.status === "insufficient_evidence" ? (
                  <p>ยังไม่มีหลักฐานเพียงพอในบันทึกนี้</p>
                ) : (
                  <p>{askData.answer}</p>
                )}
                {askData.sources.length > 0 ? (
                  <ol className="live-workspace__sources">
                    {askData.sources.map((source) => (
                      <li key={source.segmentId}>
                        <span>{sourceTime(source)} · อ้างอิง {source.citationIndex}</span>
                        <p>{source.text}</p>
                      </li>
                    ))}
                  </ol>
                ) : null}
                <p className="live-workspace__muted">
                  คำตอบนี้เป็นการอนุมานจากข้อมูลในเครื่อง · แหล่งอ้างอิง {askData.sources.length} ช่วงเสียง
                </p>
              </div>
            ) : null}
          </section>

          <section
            className="live-workspace__card"
            aria-labelledby="live-summary-title"
            aria-busy={summaryState.status === "loading"}
          >
            <div className="live-workspace__section-heading">
              <div>
                <p className="live-workspace__eyebrow">ขอบเขตการบันทึก</p>
                <h3 id="live-summary-title">สรุปของการบันทึกนี้</h3>
              </div>
              <button
                type="button"
                className="live-btn live-btn-subtle"
                disabled={!summaryCapability.available || summaryState.status === "loading"}
                onClick={() => void handleGenerateSummary()}
              >
                สรุปใหม่
              </button>
            </div>
            {selection ? <SummaryTools projectId={selection.projectId} recordingId={selection.recordingId} /> : null}
            <CapabilityNotice capability={summaryCapability}>
              ยังไม่มีรายการบันทึกให้สรุป
            </CapabilityNotice>
            {summaryState.status === "error" && summaryState.error ? (
              <p className="live-workspace__error-text" role="alert">{describeError(summaryState.error)}</p>
            ) : summaryState.status === "loading" ? (
              <p className="live-workspace__empty">กำลังอ่านหรือสร้างสรุปในเครื่อง...</p>
            ) : summaryState.status === "idle" || summaryState.status === "unavailable" ? (
              <p className="live-workspace__empty">
                {summaryState.status === "unavailable"
                  ? "การสรุปยังไม่พร้อมใช้งานในสถานะนี้"
                  : "ยังไม่ได้โหลดสรุปของการบันทึกนี้"}
              </p>
            ) : (
              <>
                {currentSummaryRows.length > 0 ? (
                  currentSummaryRows.map((row) => <SummaryRowView key={row.id} row={row} />)
                ) : (
                  <p className="live-workspace__empty">ยังไม่มีสรุปสำหรับการบันทึกนี้</p>
                )}
                {summaryPresentation.disclosures.map((disclosure) => (
                  <p
                    key={disclosure.key}
                    className={disclosure.tone === "notice" ? "live-workspace__notice" : "live-workspace__muted"}
                  >
                    {disclosure.message}
                  </p>
                ))}
              </>
            )}
          </section>

          <ExternalMeetingToolsPanel
            projectId={selection?.projectId ?? null}
            recordingId={selection?.recordingId ?? null}
            segments={Array.from(segmentFeed).map((segment) => ({
              segmentId: segment.segmentId,
              startMs: segment.startMs,
              speaker: segment.speaker,
              text: segment.text,
            }))}
          />
        </aside>
      </div>

      {leavePrompt ? (
        <div className="live-workspace__leave-dialog" role="dialog" aria-modal="true" aria-labelledby="live-leave-title">
          <div className="live-workspace__leave-card">
            <p className="live-workspace__eyebrow">กำลังบันทึกเสียงอยู่</p>
            <h3 id="live-leave-title">ยังบันทึกเสียงอยู่</h3>
            <p>การปิดหน้านี้จะไม่หยุดเสียงโดยอัตโนมัติ เลือกการกระทำที่ต้องการ</p>
            {routeStatusLoading || routedStarting || routedStopping ? (
              <p className="live-workspace__muted" role="status">กำลังตรวจหรือเปลี่ยนสถานะการบันทึก โปรดรอสักครู่ก่อนหยุดแล้วออก</p>
            ) : null}
            <div className="live-workspace__leave-actions">
              <button type="button" className="live-btn" autoFocus onClick={handleContinueAndLeave}>
                อัดต่อและออกจากหน้านี้
              </button>
              <button
                type="button"
                className="live-btn live-btn-danger"
                disabled={routeStatusLoading || routedStarting || routedStopping}
                onClick={() => void handleStopAndLeave()}
              >
                หยุดแล้วออก
              </button>
              <button type="button" className="live-btn live-btn-subtle" onClick={() => setLeavePrompt(false)}>
                อยู่หน้านี้
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
