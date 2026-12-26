import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type MutableRefObject,
} from "react";
import {
  Download,
  FolderOpen,
  History,
  Home,
  Minimize2,
  MoreHorizontal,
  PanelBottomClose,
  Radio,
  Settings2,
  SlidersHorizontal,
  Sparkles,
  Upload,
  UserRound,
  Wifi,
  X,
} from "lucide-react";
import { listMeetingActionItems, nativeInvoke, type DesktopMeetingActionItem, type LiveStatusOutput } from "../../tauri.ts";
import { CompanionPanel } from "./CompanionPanel";
import { StudioHome } from "./StudioHome";
import {
  normalizeReviewError,
  type DesktopShellProps,
  type DesktopSurface,
  type LivePhase,
  type MeetingActionItemsLoadState,
  type MaterialChoice,
  type ReadState,
  type ReviewError,
  type ThemeChoice,
  type TransparencyChoice,
} from "./contracts.ts";
import "./DesktopShell.css";
import "./LiquidGlass.css";
import "./DesktopStudio.css";

export type CaptureLifecycle = "inactive" | "starting" | "active" | "stopping";

export type ProjectPanelState =
  | "idle"
  | "loading"
  | "ready"
  | "empty"
  | "error"
  | "unavailable";

export const SURFACE_ITEMS: ReadonlyArray<{
  id: DesktopSurface;
  href: string;
  label: string;
}> = [
  { id: "home", href: "#home", label: "หน้าหลัก" },
  { id: "live", href: "#live", label: "ประชุมสด" },
  { id: "review", href: "#history", label: "บันทึกย้อนหลัง" },
];

export const THEME_ITEMS: ReadonlyArray<{ id: ThemeChoice; label: string }> = [
  { id: "system", label: "ตามระบบ" },
  { id: "light", label: "สว่าง" },
  { id: "dark", label: "มืด" },
];

const MATERIAL_ITEMS: ReadonlyArray<{ id: MaterialChoice; label: string }> = [
  { id: "glass", label: "กระจก" },
  { id: "solid", label: "ทึบ" },
];

const TRANSPARENCY_ITEMS: ReadonlyArray<{ id: TransparencyChoice; label: string }> = [
  { id: "full", label: "เต็ม" },
  { id: "reduced", label: "ลดความโปร่ง" },
];

const FUNG_MARK_PATH =
  "M32 8H68A24 24 0 0 1 92 32V68A24 24 0 0 1 68 92H32A24 24 0 0 1 8 68V32A24 24 0 0 1 32 8ZM47 22H53A14 14 0 0 1 67 36V64A14 14 0 0 1 53 78H47A14 14 0 0 1 33 64V36A14 14 0 0 1 47 22Z";

const FUNG_BRAND_MARK = (
  <svg
    className="desktop-shell__brand-mark"
    width={40}
    height={40}
    viewBox="0 0 100 100"
    aria-hidden="true"
    focusable="false"
  >
    <path fill="currentColor" fillRule="evenodd" d={FUNG_MARK_PATH} />
  </svg>
);

export const NAVIGATION_GUARD_CHOICES = [
  "continue",
  "stop",
  "stay",
] as const;

export type NavigationGuardChoice = (typeof NAVIGATION_GUARD_CHOICES)[number];

export function getCaptureLifecycle(
  liveStatus: Pick<ReadState<LiveStatusOutput>, "status" | "data">,
  livePhase: LivePhase = "idle",
): CaptureLifecycle {
  if (livePhase === "transcribing") return "stopping";
  if (liveStatus.data?.stopping) return "stopping";
  if (livePhase === "stopping") return "stopping";
  if (liveStatus.data?.active) return "active";
  if (livePhase === "starting") return "starting";
  if (livePhase === "listening" || livePhase === "degraded") return "active";
  return "inactive";
}

export function shouldGuardNavigation(
  lifecycle: CaptureLifecycle,
  leavesCaptureContext: boolean,
): boolean {
  return leavesCaptureContext && lifecycle !== "inactive";
}

export function isInactiveCapture(status: LiveStatusOutput | null | undefined): boolean {
  return status?.active === false && status.stopping === false;
}

export function resolveProjectPanelState(
  project: Pick<ReadState<unknown[]>, "status" | "data">,
): ProjectPanelState {
  if (project.status === "loading") return "loading";
  if (project.status === "error") return "error";
  if (project.status === "unavailable") return "unavailable";
  if (project.status === "ready" && Array.isArray(project.data)) {
    return project.data.length === 0 ? "empty" : "ready";
  }
  return "idle";
}

export function normalizeShellError(error: unknown): ReviewError {
  return normalizeReviewError(error);
}

const STOP_NOT_CONFIRMED_ERROR = normalizeReviewError({
  code: "LEGACY_COMMAND_FAILED",
  message: "ยังยืนยันไม่ได้ว่าการบันทึกหยุดแล้ว",
  retryable: true,
});

export function resolveStopAndLeaveError(
  status: LiveStatusOutput | null | undefined,
): ReviewError | null {
  return isInactiveCapture(status) ? null : STOP_NOT_CONFIRMED_ERROR;
}

type NavigationIntent = {
  label: string;
  leavesCaptureContext: boolean;
  /** Recording cannot go on once the app is closed. */
  closesApp?: boolean;
  action: () => void | Promise<void>;
};

type SurfaceNavigationProps = {
  activeSurface: DesktopSurface;
  onNavigate: (surface: DesktopSurface, initiator: HTMLElement) => void;
};

function SurfaceNavigation({ activeSurface, onNavigate }: SurfaceNavigationProps) {
  return (
    <nav className="desktop-shell__nav" aria-label="พื้นที่ทำงานหลัก">
      {SURFACE_ITEMS.map((item) => (
        <a
          key={item.id}
          className={`desktop-shell__nav-link${activeSurface === item.id ? " is-active" : ""}`}
          href={item.href}
          aria-current={activeSurface === item.id ? "page" : undefined}
          onClick={(event) => {
            event.preventDefault();
            onNavigate(item.id, event.currentTarget);
          }}
        >
          <span className="desktop-shell__nav-icon" aria-hidden="true">
            {item.id === "home" ? <Home size={17} /> : item.id === "live" ? <Radio size={17} /> : item.id === "review" ? <History size={17} /> : <FolderOpen size={17} />}
          </span>
          <span className="desktop-shell__nav-label">{item.label}</span>
        </a>
      ))}
    </nav>
  );
}

type ThemeChoiceProps = {
  theme: ThemeChoice;
  onChange: (theme: ThemeChoice) => void;
};

function ThemeChoice({ theme, onChange }: ThemeChoiceProps) {
  return (
    <label className="desktop-shell__theme-choice" htmlFor="desktop-shell-theme">
      <span>ธีม</span>
      <select
        id="desktop-shell-theme"
        value={theme}
        onChange={(event) => onChange(event.target.value as ThemeChoice)}
      >
        {THEME_ITEMS.map((item) => (
          <option key={item.id} value={item.id}>
            {item.label}
          </option>
        ))}
      </select>
    </label>
  );
}

type MaterialSelectProps = {
  material: MaterialChoice;
  onChange: (material: MaterialChoice) => void;
};

function MaterialSelect({ material, onChange }: MaterialSelectProps) {
  return (
    <label className="desktop-shell__theme-choice" htmlFor="desktop-shell-material">
      <span>วัสดุ</span>
      <select
        id="desktop-shell-material"
        value={material}
        onChange={(event) => onChange(event.target.value as MaterialChoice)}
      >
        {MATERIAL_ITEMS.map((item) => (
          <option key={item.id} value={item.id}>
            {item.label}
          </option>
        ))}
      </select>
    </label>
  );
}

type TransparencySelectProps = {
  transparency: TransparencyChoice;
  onChange: (transparency: TransparencyChoice) => void;
};

function TransparencySelect({ transparency, onChange }: TransparencySelectProps) {
  return (
    <label className="desktop-shell__theme-choice" htmlFor="desktop-shell-transparency">
      <span>โปร่ง</span>
      <select
        id="desktop-shell-transparency"
        value={transparency}
        onChange={(event) => onChange(event.target.value as TransparencyChoice)}
      >
        {TRANSPARENCY_ITEMS.map((item) => (
          <option key={item.id} value={item.id}>
            {item.label}
          </option>
        ))}
      </select>
    </label>
  );
}

type SidebarActionButtonProps = {
  icon: JSX.Element;
  label: string;
  onClick: (event: ReactMouseEvent<HTMLButtonElement>) => void;
  buttonRef?: MutableRefObject<HTMLButtonElement | null>;
  disabled?: boolean;
  title?: string;
  active?: boolean;
};

function SidebarActionButton({
  icon,
  label,
  onClick,
  buttonRef,
  disabled = false,
  title,
  active = false,
}: SidebarActionButtonProps) {
  return (
    <button
      ref={buttonRef}
      className={`desktop-shell__sidebar-action${active ? " is-active" : ""}`}
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={title ?? label}
      aria-label={label}
    >
      <span className="desktop-shell__sidebar-action-icon" aria-hidden="true">
        {icon}
      </span>
      <span className="desktop-shell__sidebar-action-label">{label}</span>
    </button>
  );
}

type AppearanceSurfaceProps = {
  theme: ThemeChoice;
  material: MaterialChoice;
  transparency: TransparencyChoice;
  onThemeChange: (theme: ThemeChoice) => void;
  onMaterialChange: (material: MaterialChoice) => void;
  onTransparencyChange: (transparency: TransparencyChoice) => void;
};

function AppearanceSurface({
  theme,
  material,
  transparency,
  onThemeChange,
  onMaterialChange,
  onTransparencyChange,
}: AppearanceSurfaceProps) {
  return (
    <section className="desktop-shell__appearance-page" aria-labelledby="desktop-shell-appearance-heading">
      <header className="desktop-shell__appearance-page-header">
        <div className="desktop-shell__section-kicker">ลักษณะ</div>
        <h2 id="desktop-shell-appearance-heading">ลักษณะและธีม</h2>
        <p>ปรับวิธีแสดงผลของ FUNG โดยไม่เปลี่ยนโครงการ การบันทึก หรือสถานะการเชื่อมต่อ</p>
      </header>
      <div className="desktop-shell__appearance-page-grid">
        <ThemeChoice theme={theme} onChange={onThemeChange} />
        <MaterialSelect material={material} onChange={onMaterialChange} />
        <TransparencySelect transparency={transparency} onChange={onTransparencyChange} />
      </div>
      <p className="desktop-shell__appearance-page-note">
        กระจกเต็มจะแสดง ambient background ผ่านพื้นผิวที่รองรับ; ลดความโปร่งใช้ fallback ที่อ่านง่ายขึ้น
      </p>
    </section>
  );
}

type ProjectPanelProps = {
  project: DesktopShellProps["project"];
  selectedProjectId: string | null;
  selection: DesktopShellProps["selection"];
  onSelectProject: (projectId: string, initiator: HTMLElement) => void;
};

function ProjectPanel({
  project,
  selectedProjectId,
  selection,
  onSelectProject,
}: ProjectPanelProps) {
  const panelState = resolveProjectPanelState(project);
  const projects = project.data ?? [];
  const selectedProject = projects.find((item) => item.id === selectedProjectId) ?? null;
  const selectionBelongsToProject =
    selection !== null && selectedProjectId !== null && selection.projectId === selectedProjectId;

  return (
    <section
      className="desktop-shell__project-panel"
      aria-labelledby="desktop-shell-project-heading"
      aria-busy={panelState === "loading"}
    >
      <div className="desktop-shell__section-kicker">พื้นที่ในเครื่อง</div>
      <h2 id="desktop-shell-project-heading">โครงการ</h2>

      {panelState === "loading" ? (
        <div className="desktop-shell__state-card desktop-shell__state-card--loading" role="status">
          <strong>กำลังอ่านโครงการในเครื่อง</strong>
          <p>รายการโครงการกำลังโหลดอยู่ การเลือกที่ทำงานจะพร้อมใช้เมื่ออ่านเสร็จ</p>
        </div>
      ) : null}

      {panelState === "error" ? (
        <div className="desktop-shell__state-card desktop-shell__state-card--error" role="alert">
          <strong>อ่านโครงการไม่สำเร็จ</strong>
          <p>{normalizeShellError(project.error).message}</p>
          <span className="desktop-shell__error-code">รหัส {normalizeShellError(project.error).code}</span>
        </div>
      ) : null}

      {panelState === "unavailable" ? (
        <div className="desktop-shell__state-card desktop-shell__state-card--unavailable" role="status">
          <strong>รายการโครงการยังไม่พร้อมใช้งาน</strong>
          <p>พื้นที่นี้ต้องอ่านจาก FUNG Desktop จึงจะแสดงโครงการจริงได้</p>
        </div>
      ) : null}

      {panelState === "idle" ? (
        <div className="desktop-shell__state-card" role="status">
          <strong>ยังไม่ได้อ่านรายการโครงการ</strong>
          <p>รอข้อมูลจากเจ้าของพื้นที่ทำงาน</p>
        </div>
      ) : null}

      {panelState === "empty" ? (
        <div className="desktop-shell__state-card" role="status">
          <strong>ยังไม่มีโครงการในเครื่อง</strong>
          <p>เริ่มจากประชุมสดหรือนำเข้าไฟล์เพื่อสร้างงานในพื้นที่ของคุณ</p>
        </div>
      ) : null}

      {panelState === "ready" ? (
        <div className="desktop-shell__project-controls">
          <label htmlFor="desktop-shell-project-select">โครงการที่เลือก</label>
          <select
            id="desktop-shell-project-select"
            value={selectedProjectId ?? ""}
            aria-describedby="desktop-shell-project-help"
            onChange={(event) => {
              if (event.target.value) onSelectProject(event.target.value, event.currentTarget);
            }}
          >
            <option value="" disabled>
              เลือกโครงการ
            </option>
            {projects.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
          <p id="desktop-shell-project-help" className="desktop-shell__field-help">
            {selectedProject ? selectedProject.name : "ยังไม่ได้เลือกโครงการ"}
          </p>
        </div>
      ) : null}

      <div className="desktop-shell__recording-context" aria-live="polite">
        <span>บันทึกที่เลือก</span>
        <strong>
          {selection === null
            ? "ยังไม่ได้เลือกบันทึก"
            : selectionBelongsToProject
              ? "เลือกบันทึกไว้แล้ว"
              : "รอจับคู่กับโครงการที่เลือก"}
        </strong>
        <p>
          {selection === null
            ? "การเลือกโครงการไม่เริ่มบันทึกหรือเล่นเสียงโดยอัตโนมัติ"
            : selectionBelongsToProject
              ? "รายละเอียดและการกระทำจะใช้คู่โครงการกับบันทึกเดียวกัน"
              : "ข้อมูลบันทึกจะไม่ถูกสรุปแทนโครงการอื่น"}
        </p>
      </div>
    </section>
  );
}

const SURFACE_COPY: Record<DesktopSurface, { kicker: string; title: string; description: string }> = {
  home: {
    kicker: "หน้าหลัก",
    title: "พื้นที่ส่วนตัวสำหรับการฟังและทบทวน",
    description: "ข้อมูลหลักยังอยู่บนอุปกรณ์ของคุณ และทุกหน้าจะบอกขอบเขตของข้อมูลที่อ่านได้",
  },
  live: {
    kicker: "ประชุมสด",
    title: "เปิดพื้นที่ประชุมสด",
    description: "ตรวจดูสถานะและการทำงานของการบันทึกจากเจ้าของเซสชันเดิม",
  },
  review: {
    kicker: "บันทึกย้อนหลัง / ทบทวน",
    title: "ทบทวนบันทึกที่เลือก",
    description: "อ่านเนื้อหาและการกระทำของบันทึกที่จับคู่กับโครงการนี้เท่านั้น",
  },
  output: {
    kicker: "ตำแหน่งจัดเก็บ",
    title: "ตำแหน่งจัดเก็บไฟล์บันทึก",
    description: "เลือกโฟลเดอร์สำหรับไฟล์ใหม่ โดยไฟล์เดิมยังอยู่ที่ตำแหน่งเดิมและเปิดอ่านได้",
  },
  appearance: {
    kicker: "ลักษณะ",
    title: "ลักษณะและธีม",
    description: "ปรับวัสดุ ความโปร่ง และธีมของ FUNG โดยไม่เปลี่ยนข้อมูลหรือสถานะการบันทึก",
  },
};

type SurfaceIntroProps = {
  activeSurface: DesktopSurface;
  scopeChoice: DesktopShellProps["scopeChoice"];
  headingRef: MutableRefObject<HTMLHeadingElement | null>;
};

function SurfaceIntro({ activeSurface, scopeChoice, headingRef }: SurfaceIntroProps) {
  const copy = SURFACE_COPY[activeSurface];
  const scopeLabel =
    scopeChoice === "B" ? "ประวัติและการทบทวนตามบันทึก" : "การทบทวนบันทึกปัจจุบัน";

  return (
    <header className="desktop-shell__surface-intro">
      <div className="desktop-shell__section-kicker">{copy.kicker}</div>
      <h1 ref={headingRef} id="desktop-shell-main-heading" tabIndex={-1}>
        {copy.title}
      </h1>
      <p>{copy.description}</p>
      {activeSurface === "live" || activeSurface === "review" ? (
        <span className="desktop-shell__scope-note">ขอบเขต: {scopeLabel}</span>
      ) : null}
    </header>
  );
}

type CaptureStripProps = {
  lifecycle: CaptureLifecycle;
  livePhase: LivePhase;
  stopState: "idle" | "stopping" | "complete" | "error";
  stopError: ReviewError | null;
  onShowLive: () => void;
  onStop: () => void;
};

function CaptureStrip({ lifecycle, livePhase, stopState, stopError, onShowLive, onStop }: CaptureStripProps) {
  const isStopping = lifecycle === "stopping" || stopState === "stopping";
  const isStarting = lifecycle === "starting";
  const isComplete = stopState === "complete";
  const isFinalizing = livePhase === "transcribing";
  const title = isStopping
    ? isFinalizing
      ? "กำลังประมวลผลเสียงช่วงสุดท้าย"
      : "กำลังหยุดบันทึก"
    : isStarting
      ? "กำลังเตรียมการบันทึก"
      : isComplete
        ? "หยุดบันทึกแล้ว"
        : "ยังบันทึกเสียงอยู่";
  const detail = isStopping
    ? isFinalizing
      ? "กำลังจัดการเสียงที่ค้างและปิดเซสชัน รอ Desktop ยืนยันก่อนเริ่มรอบใหม่หรือเปิด playback"
      : "Desktop กำลังปิดเซสชัน รอการยืนยันก่อนเริ่มอัดหรือเปิด playback รอบใหม่"
    : isStarting
      ? "การเริ่มต้นยังไม่เสร็จ หลีกเลี่ยงการเริ่มซ้ำ"
      : isComplete
        ? "ได้รับการยืนยันการหยุดแล้ว รอหน้าหลักรับสถานะล่าสุด"
        : "สามารถเปิดประชุมสดหรือหยุดจากแถบนี้ได้ทุกหน้า";

  return (
    <aside
      className="desktop-shell__capture-strip"
      aria-label="สถานะการบันทึก"
      aria-live="polite"
      aria-busy={isStarting || isStopping}
    >
      <span className="desktop-shell__capture-dot" aria-hidden="true" />
      <div className="desktop-shell__capture-copy">
        <strong>{title}</strong>
        <span>{detail}</span>
        {stopError ? (
          <span className="desktop-shell__capture-error" role="alert">
            หยุดบันทึกไม่สำเร็จ: {stopError.message} (รหัส {stopError.code})
          </span>
        ) : null}
      </div>
      <div className="desktop-shell__capture-actions">
        <button className="desktop-shell__button desktop-shell__button--quiet" type="button" onClick={onShowLive}>
          กลับไปประชุมสด
        </button>
        <button
          className="desktop-shell__button desktop-shell__button--danger"
          type="button"
          onClick={onStop}
          disabled={isStopping || isComplete}
          aria-describedby={stopError ? "desktop-shell-capture-stop-error" : undefined}
        >
          {isStopping ? "กำลังหยุด..." : isComplete ? "หยุดแล้ว" : "หยุดบันทึก"}
        </button>
      </div>
      {stopError ? <span id="desktop-shell-capture-stop-error" className="desktop-shell__sr-only">{stopError.message}</span> : null}
    </aside>
  );
}

type LiveStatusNoticeProps = {
  liveStatus: DesktopShellProps["liveStatus"];
};

function LiveStatusNotice({ liveStatus }: LiveStatusNoticeProps) {
  if (liveStatus.status !== "error" && liveStatus.status !== "unavailable") return null;
  const error = normalizeShellError(liveStatus.error);
  return (
    <div className="desktop-shell__state-card desktop-shell__state-card--error" role="alert">
      <strong>
        {liveStatus.status === "unavailable" ? "สถานะการบันทึกยังไม่พร้อมอ่าน" : "อ่านสถานะการบันทึกไม่สำเร็จ"}
      </strong>
      <p>{error.message}</p>
      <span className="desktop-shell__error-code">รหัส {error.code}</span>
    </div>
  );
}

type NavigationGuardDialogProps = {
  dialogRef: MutableRefObject<HTMLDivElement | null>;
  destinationLabel: string;
  closesApp?: boolean;
  busy: boolean;
  error: ReviewError | null;
  onKeyDown: (event: ReactKeyboardEvent<HTMLDivElement>) => void;
  onContinue: () => void;
  onStop: () => void;
  onStay: () => void;
};

export function NavigationGuardDialog({
  dialogRef,
  destinationLabel,
  closesApp = false,
  busy,
  error,
  onKeyDown,
  onContinue,
  onStop,
  onStay,
}: NavigationGuardDialogProps) {
  return (
    <div className="desktop-shell__modal-layer">
      <div className="desktop-shell__modal-backdrop" aria-hidden="true" />
      <div
        ref={dialogRef}
        className="desktop-shell__dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="desktop-shell-guard-title"
        aria-describedby="desktop-shell-guard-description"
        aria-busy={busy}
        onKeyDown={onKeyDown}
      >
        <div className="desktop-shell__section-kicker">ต้องยืนยันก่อนออก</div>
        <h2 id="desktop-shell-guard-title">ยังบันทึกเสียงอยู่</h2>
        <p id="desktop-shell-guard-description">
          {closesApp
            ? "ปิดแอปแล้วจะบันทึกต่อไม่ได้ เลือกหยุดแล้วปิด หรืออยู่หน้านี้เพื่อบันทึกต่อ"
            : `ปลายทางคือ “${destinationLabel}” เลือกว่าจะบันทึกต่อ หยุดให้เรียบร้อยก่อนออก หรืออยู่หน้านี้`}
        </p>
        {error ? (
          <div className="desktop-shell__dialog-error" role="alert">
            <strong>หยุดบันทึกยังไม่สำเร็จ</strong>
            <span>{error.message}</span>
            <small>เซสชันยังอยู่หน้านี้ คุณลองใหม่หรือเลือกอยู่หน้านี้ได้</small>
          </div>
        ) : null}
        <div className="desktop-shell__dialog-actions">
          <button
            className="desktop-shell__button desktop-shell__button--secondary"
            type="button"
            data-guard-default="true"
            onClick={onStay}
          >
            อยู่หน้านี้
          </button>
          {closesApp ? null : (
            <button
              className="desktop-shell__button desktop-shell__button--quiet"
              type="button"
              onClick={onContinue}
              disabled={busy}
            >
              อัดต่อและออกจากหน้านี้
            </button>
          )}
          <button
            className="desktop-shell__button desktop-shell__button--danger"
            type="button"
            onClick={onStop}
            disabled={busy}
          >
            {busy ? "กำลังยืนยันการหยุด..." : closesApp ? "หยุดและปิด" : "หยุดแล้วออก"}
          </button>
        </div>
        <p className="desktop-shell__dialog-help">Esc จะอยู่หน้านี้และคืนโฟกัสให้ปุ่มเดิม</p>
      </div>
    </div>
  );
}

function getFocusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(
    container.querySelectorAll<HTMLElement>(
      'a[href], button:not([disabled]), select:not([disabled]), input:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((element) => !element.hasAttribute("aria-hidden"));
}

export function DesktopShell({
  scopeChoice,
  project,
  selectedProjectId,
  selection,
  activeSurface,
  liveStatus,
  livePhase = "idle",
  theme,
  mainContent,
  settingsSlot,
  pairingSlot,
  recoverySlot,
  actions,
}: DesktopShellProps) {
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const restoreFocusRef = useRef<HTMLElement | null>(null);
  const guardGenerationRef = useRef(0);
  const [pendingNavigation, setPendingNavigation] = useState<NavigationIntent | null>(null);
  const [guardBusy, setGuardBusy] = useState(false);
  const [guardError, setGuardError] = useState<ReviewError | null>(null);
  const [actionError, setActionError] = useState<ReviewError | null>(null);
  const [stripStopState, setStripStopState] = useState<"idle" | "stopping" | "complete" | "error">("idle");
  const [stripStopError, setStripStopError] = useState<ReviewError | null>(null);
  const [material, setMaterial] = useState<MaterialChoice>("glass");
  const [transparency, setTransparency] = useState<TransparencyChoice>("full");
  const [companionOpen, setCompanionOpen] = useState(false);
  const [meetingActionItems, setMeetingActionItems] = useState<MeetingActionItemsLoadState>({
    status: "loading",
    data: null,
    error: null,
  });
  const companionTriggerRef = useRef<HTMLButtonElement | null>(null);
  const projectMenuRef = useRef<HTMLDetailsElement | null>(null);
  const utilityMenuRef = useRef<HTMLDetailsElement | null>(null);
  const companionWasOpenRef = useRef(false);
  const captureLifecycle = getCaptureLifecycle(liveStatus, livePhase);

  useEffect(() => {
    if (!nativeInvoke) return;
    // Windows Acrylic is applied to the full rectangular HWND, so its tint
    // leaks beyond the rounded CSS shell. Keep the native window transparent
    // and render the glass material inside the clipped shell instead.
    void nativeInvoke<void>("desktop_window_set_glass", { enabled: false }).catch((error) => {
      console.warn("[desktop-glass] could not clear the full-window backdrop", error);
    });
  }, []);

  useEffect(() => {
    const closeOutsideMenus = (event: PointerEvent) => {
      for (const menu of [projectMenuRef.current, utilityMenuRef.current]) {
        if (menu?.open && event.target instanceof Node && !menu.contains(event.target)) menu.open = false;
      }
    };
    document.addEventListener("pointerdown", closeOutsideMenus);
    return () => document.removeEventListener("pointerdown", closeOutsideMenus);
  }, []);

  useEffect(() => {
    if (companionWasOpenRef.current && !companionOpen) companionTriggerRef.current?.focus();
    companionWasOpenRef.current = companionOpen;
  }, [companionOpen]);

  useEffect(() => {
    headingRef.current?.focus();
  }, [activeSurface]);

  useEffect(() => {
    if (activeSurface !== "home") return;
    if (!nativeInvoke) {
      setMeetingActionItems({ status: "unavailable", data: null, error: null });
      return;
    }

    let current = true;
    setMeetingActionItems({ status: "loading", data: null, error: null });
    void listMeetingActionItems()
      .then((data) => {
        if (current) setMeetingActionItems({ status: "ready", data, error: null });
      })
      .catch((error: unknown) => {
        if (current) setMeetingActionItems({
          status: "error",
          data: null,
          error: error instanceof Error ? error.message : "อ่านรายการงานไม่สำเร็จ",
        });
      });
    return () => { current = false; };
  }, [activeSurface]);

  useEffect(() => {
    if (captureLifecycle === "inactive") {
      setStripStopState("idle");
      setStripStopError(null);
    }
  }, [captureLifecycle]);

  useEffect(() => {
    if (pendingNavigation) {
      const defaultButton = dialogRef.current?.querySelector<HTMLElement>("[data-guard-default='true']");
      defaultButton?.focus();
      return;
    }

    const restoreTarget = restoreFocusRef.current;
    restoreFocusRef.current = null;
    if (restoreTarget?.isConnected) {
      const closedMenu = restoreTarget.closest<HTMLDetailsElement>("details:not([open])");
      (closedMenu?.querySelector<HTMLElement>("summary") ?? restoreTarget).focus();
    }
  }, [pendingNavigation]);

  const runAction = async (action: () => void | Promise<void>) => {
    setActionError(null);
    try {
      await action();
    } catch (error) {
      setActionError(normalizeShellError(error));
    }
  };

  const runNavigation = (intent: NavigationIntent) => {
    void runAction(intent.action);
  };

  const requestNavigation = (intent: NavigationIntent, initiator: HTMLElement) => {
    if (!shouldGuardNavigation(captureLifecycle, intent.leavesCaptureContext)) {
      runNavigation(intent);
      return;
    }

    guardGenerationRef.current += 1;
    restoreFocusRef.current = initiator;
    setGuardError(null);
    setGuardBusy(false);
    setPendingNavigation(intent);
  };

  const requestSurface = (surface: DesktopSurface, initiator: HTMLElement) => {
    const surfaceAction =
      surface === "home"
        ? actions.showHome
        : surface === "live"
          ? actions.showLive
          : surface === "review"
            ? actions.showReview
            : surface === "output"
              ? actions.showOutput
              : actions.showAppearance;
    requestNavigation(
      {
        label: SURFACE_COPY[surface].kicker,
        leavesCaptureContext: surface !== "live",
        action: surfaceAction,
      },
      initiator,
    );
  };

  const requestProject = (projectId: string, initiator: HTMLElement) => {
    if (projectId === selectedProjectId) return;
    requestNavigation(
      {
        label: "โครงการใหม่",
        leavesCaptureContext: true,
        action: () => actions.selectProject(projectId),
      },
      initiator,
    );
  };

  const requestSettings = (initiator: HTMLElement) => {
    requestNavigation(
      { label: "ตั้งค่า", leavesCaptureContext: true, action: actions.openSettings },
      initiator,
    );
  };

  const requestAccount = (initiator: HTMLElement) => {
    requestNavigation(
      { label: "บัญชี", leavesCaptureContext: true, action: actions.openAccount },
      initiator,
    );
  };

  const requestCloseWindow = (initiator: HTMLElement) => {
    requestNavigation(
      { label: "ปิดแอป", leavesCaptureContext: true, closesApp: true, action: actions.closeWindow },
      initiator,
    );
  };

  const requestOpenActionItem = (item: DesktopMeetingActionItem, initiator: HTMLElement) => {
    requestNavigation(
      {
        label: "บันทึกต้นทาง",
        leavesCaptureContext: true,
        action: () => {
          actions.selectRecording({ projectId: item.projectId, recordingId: item.recordingId });
          actions.showReview();
        },
      },
      initiator,
    );
  };

  const requestPairing = (initiator: HTMLElement) => {
    requestNavigation(
      { label: "จับคู่อุปกรณ์", leavesCaptureContext: true, action: actions.openPairing },
      initiator,
    );
  };

  const closeGuard = () => {
    guardGenerationRef.current += 1;
    setGuardBusy(false);
    setGuardError(null);
    setPendingNavigation(null);
  };

  const handleContinue = () => {
    const intent = pendingNavigation;
    if (!intent) return;
    closeGuard();
    runNavigation(intent);
  };

  const handleStopAndLeave = async () => {
    const intent = pendingNavigation;
    if (!intent || guardBusy) return;
    const generation = guardGenerationRef.current;
    setGuardBusy(true);
    setGuardError(null);
    try {
      const stoppedStatus = await actions.stopAndLeave();
      if (generation !== guardGenerationRef.current) return;
      const stopError = resolveStopAndLeaveError(stoppedStatus);
      if (stopError) {
        setGuardError(stopError);
        return;
      }
      guardGenerationRef.current += 1;
      setPendingNavigation(null);
      runNavigation(intent);
    } catch (error) {
      if (generation === guardGenerationRef.current) setGuardError(normalizeShellError(error));
    } finally {
      if (generation === guardGenerationRef.current) setGuardBusy(false);
    }
  };

  const handleGuardKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closeGuard();
      return;
    }
    if (event.key !== "Tab" || !dialogRef.current) return;
    const focusable = getFocusableElements(dialogRef.current);
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  };

  const handleStripStop = async () => {
    if (stripStopState === "stopping" || stripStopState === "complete") return;
    setStripStopState("stopping");
    setStripStopError(null);
    try {
      const stoppedStatus = await actions.stopAndLeave();
      const stopError = resolveStopAndLeaveError(stoppedStatus);
      if (stopError) {
        setStripStopState("error");
        setStripStopError(stopError);
        return;
      }
      setStripStopState("complete");
    } catch (error) {
      setStripStopState("error");
      setStripStopError(normalizeShellError(error));
    }
  };

  const themeClass = theme === "dark" ? "desktop-shell--dark" : theme === "light" ? "desktop-shell--light" : "desktop-shell--system";

  return (
    <div
      className={`desktop-shell ${themeClass}`}
      data-fung-root="true"
      data-layout="studio"
      data-theme={theme}
      data-surface={activeSurface}
      data-material={material}
      data-transparency={transparency}
    >
      <a className="desktop-shell__skip-link" href="#desktop-shell-main">
        ข้ามไปยังเนื้อหาหลัก
      </a>

      {captureLifecycle !== "inactive" ? (
        <CaptureStrip
          lifecycle={captureLifecycle}
          livePhase={livePhase}
          stopState={stripStopState}
          stopError={stripStopError}
          onShowLive={() => requestSurface("live", headingRef.current ?? document.body)}
          onStop={() => void handleStripStop()}
        />
      ) : null}

      <div className="desktop-shell__body">
        <main id="desktop-shell-main" className="desktop-shell__main" tabIndex={-1}>
          {recoverySlot ? <div className="desktop-shell__recovery-slot">{recoverySlot}</div> : null}
          {activeSurface !== "home" && activeSurface !== "live" ? (
            <SurfaceIntro activeSurface={activeSurface} scopeChoice={scopeChoice} headingRef={headingRef} />
          ) : null}
          {actionError ? (
            <div className="desktop-shell__action-error" role="alert">
              <strong>ทำรายการไม่สำเร็จ</strong>
              <span>{actionError.message}</span>
              <small>รหัส {actionError.code}</small>
            </div>
          ) : null}
          {activeSurface === "home" ? (
            <StudioHome
              project={project}
              selectedProjectId={selectedProjectId}
              liveStatus={liveStatus}
              captureActive={captureLifecycle !== "inactive"}
              actionItems={meetingActionItems}
              headingRef={headingRef}
              onNavigate={requestSurface}
              onOpenActionItem={requestOpenActionItem}
              onImport={() => void runAction(actions.importMedia)}
              onProjects={() => {
                if (projectMenuRef.current) {
                  projectMenuRef.current.open = true;
                  projectMenuRef.current.querySelector<HTMLElement>("summary")?.focus();
                }
              }}
            />
          ) : null}
          {activeSurface === "live" || activeSurface === "review" ? <LiveStatusNotice liveStatus={liveStatus} /> : null}
          {activeSurface === "appearance" ? (
            <div className="desktop-shell__surface-content" aria-label="เนื้อหาลักษณะ">
              <AppearanceSurface
                theme={theme}
                material={material}
                transparency={transparency}
                onThemeChange={actions.setTheme}
                onMaterialChange={setMaterial}
                onTransparencyChange={setTransparency}
              />
            </div>
          ) : (
            <section
              hidden={activeSurface === "home"}
              className={`desktop-shell__surface-content${activeSurface === "output" ? " desktop-shell__surface-content--output" : ""}`}
              aria-label={`เนื้อหา${SURFACE_COPY[activeSurface].kicker}`}
            >
              {mainContent}
            </section>
          )}
        </main>
      </div>

      <footer className="desktop-shell__dock" data-tauri-drag-region>
        <div className="desktop-shell__brand" role="img" aria-label="FUNG Quiet Archive" data-tauri-drag-region>
          {FUNG_BRAND_MARK}<span className="desktop-shell__brand-wordmark">FUNG</span>
        </div>
        <div className="desktop-shell__dock-navigation">
          <SurfaceNavigation activeSurface={activeSurface} onNavigate={requestSurface} />
          <button className={`desktop-shell__dock-companion${companionOpen ? " is-active" : ""}`} type="button" ref={companionTriggerRef} onClick={() => setCompanionOpen((current) => !current)} aria-expanded={companionOpen}><Sparkles size={16} /><span>ผู้ช่วย AI</span></button>
        </div>
        <div className="desktop-shell__dock-tools">
          <details ref={projectMenuRef} className="desktop-shell__sidebar-context desktop-shell__project-menu" onKeyDown={(event) => { if (event.key === "Escape") { event.currentTarget.open = false; event.currentTarget.querySelector<HTMLElement>("summary")?.focus(); } }}>
            <summary className="desktop-shell__project-toggle" aria-label="โครงการในเครื่อง" title="โครงการในเครื่อง"><FolderOpen size={17} /></summary>
            <div className="desktop-shell__project-details">
              <ProjectPanel project={project} selectedProjectId={selectedProjectId} selection={selection} onSelectProject={requestProject} />
              {captureLifecycle !== "inactive" ? <div className="desktop-shell__sidebar-note"><strong>มีเซสชันบันทึกอยู่</strong></div> : null}
              <button className="desktop-shell__button" type="button" onClick={() => { if (projectMenuRef.current) { projectMenuRef.current.open = false; projectMenuRef.current.querySelector<HTMLElement>("summary")?.focus(); } }}>ปิดรายการโครงการ</button>
            </div>
          </details>
          <button type="button" className="desktop-shell__dock-icon" aria-label="ตั้งค่า" title="ตั้งค่า" onClick={(event) => requestSettings(event.currentTarget)}><Settings2 size={17} /></button>
          <details ref={utilityMenuRef} className="desktop-shell__utility-menu" onKeyDown={(event) => { if (event.key === "Escape") { event.currentTarget.open = false; event.currentTarget.querySelector<HTMLElement>("summary")?.focus(); } }}>
            <summary
              className={`desktop-shell__dock-icon${activeSurface === "output" || activeSurface === "appearance" ? " is-active" : ""}`}
              aria-label="เพิ่มเติม"
              aria-current={activeSurface === "output" || activeSurface === "appearance" ? "page" : undefined}
              title="เพิ่มเติม"
            >
              <MoreHorizontal size={18} />
            </summary>
            <div className="desktop-shell__utility-actions" onClick={(event) => { if ((event.target as HTMLElement).closest("button")) event.currentTarget.parentElement?.removeAttribute("open"); }}>
              <div className="desktop-shell__utility-group" role="group" aria-label="ไฟล์และการจัดเก็บ">
                <p className="desktop-shell__utility-heading">ไฟล์และการจัดเก็บ</p>
                <SidebarActionButton icon={<Upload size={17} />} label="นำเข้าไฟล์" onClick={() => void runAction(actions.importMedia)} />
                <SidebarActionButton icon={<Download size={17} />} label="ส่งออก" disabled={actions.exportDisabled} title={actions.exportTitle} onClick={() => void runAction(actions.exportMedia)} />
                <SidebarActionButton icon={<FolderOpen size={17} />} label="ตำแหน่งจัดเก็บ" onClick={(event) => requestSurface("output", event.currentTarget)} />
              </div>
              <div className="desktop-shell__utility-group" role="group" aria-label="อุปกรณ์และลักษณะ">
                <p className="desktop-shell__utility-heading">อุปกรณ์และลักษณะ</p>
                <SidebarActionButton icon={<Wifi size={17} />} label="จับคู่อุปกรณ์" onClick={(event) => requestPairing(event.currentTarget)} />
                <SidebarActionButton icon={<SlidersHorizontal size={17} />} label="ลักษณะ" onClick={(event) => requestSurface("appearance", event.currentTarget)} />
                <SidebarActionButton icon={<UserRound size={17} />} label="บัญชี" onClick={(event) => requestAccount(event.currentTarget)} />
              </div>
            </div>
          </details>
          <button type="button" className="desktop-shell__dock-icon" aria-label="ย่อหน้าต่าง" title="ย่อหน้าต่าง" onClick={() => void runAction(actions.minimizeWindow)}><Minimize2 size={17} /></button>
          <button type="button" className="desktop-shell__dock-icon" aria-label="ซ่อนลงถาดระบบ" title="ซ่อนลงถาดระบบ" onClick={() => void runAction(actions.hideWindowToTray)}><PanelBottomClose size={17} /></button>
          <button
            type="button"
            className="desktop-shell__close-button"
            aria-label="ปิดแอป"
            title="ปิดแอป"
            onClick={(event) => requestCloseWindow(event.currentTarget)}
          >
            <X size={16} aria-hidden="true" />
          </button>
        </div>
      </footer>

      {companionOpen ? (
        <div id="fung-companion-panel">
          <CompanionPanel
            activeSurface={activeSurface}
            captureLifecycle={captureLifecycle}
            selection={selection}
            theme={theme}
            onClose={() => setCompanionOpen(false)}
            onNavigate={(surface, initiator) => {
              setCompanionOpen(false);
              requestSurface(surface, initiator);
            }}
            onOpenSettings={(initiator) => {
              setCompanionOpen(false);
              requestSettings(initiator);
            }}
          />
        </div>
      ) : null}

      {settingsSlot ? <div className="desktop-shell__owned-slot desktop-shell__owned-slot--settings">{settingsSlot}</div> : null}
      {pairingSlot ? <div className="desktop-shell__owned-slot desktop-shell__owned-slot--pairing">{pairingSlot}</div> : null}

      {pendingNavigation ? (
        <NavigationGuardDialog
          dialogRef={dialogRef}
          destinationLabel={pendingNavigation.label}
          closesApp={pendingNavigation.closesApp}
          busy={guardBusy}
          error={guardError}
          onKeyDown={handleGuardKeyDown}
          onContinue={handleContinue}
          onStop={() => void handleStopAndLeave()}
          onStay={closeGuard}
        />
      ) : null}
    </div>
  );
}

export default DesktopShell;
