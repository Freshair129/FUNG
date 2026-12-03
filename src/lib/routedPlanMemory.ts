/**
 * Remembers the last validated routed capture plan across restarts (#129).
 *
 * Only a minimal description is kept: per route the application's image path
 * (stable across launches, unlike the PID), the endpoint id and the label,
 * plus the microphone endpoint id. Source ids are single-use and are never
 * stored. A restored plan is a set of drafts only: it still has to pass
 * "ตรวจเส้นทาง" before it can start, and nothing here starts a recording.
 */

export const ROUTED_PLAN_STORAGE_KEY = "fung.desktop.routedPlan.v1";
export const ROUTED_PLAN_SCHEMA_VERSION = 1;
const MAX_ROUTES = 2;
const MAX_LABEL = 64;

export type SavedRoutedRoute = {
  /** Executable image path of the routed application. */
  appImagePath: string;
  endpointId: string;
  label: string;
};

export type SavedRoutedPlan = {
  schemaVersion: typeof ROUTED_PLAN_SCHEMA_VERSION;
  routes: SavedRoutedRoute[];
  microphoneEndpointId: string;
};

/** The parts of a `CaptureRoutePlan` this module reads. */
export type DescribablePlan = {
  routes: ReadonlyArray<{
    label: string;
    endpointId: string;
    application: { imagePath: string };
  }>;
  microphone: { endpointId: string } | null;
};

/** One application the routed picker can offer right now. */
export type RestoreApplication = {
  processId: number;
  imagePath: string;
};

export type RestoreInventory = {
  applications: readonly RestoreApplication[];
  /** Active render endpoints offered for routes. */
  endpointIds: readonly string[];
  /** Endpoints that hold a system default role; routes must not use them. */
  defaultEndpointIds: readonly string[];
  /** Active capture endpoints offered as the microphone. */
  inputIds: readonly string[];
};

export type RouteRestoreIssue =
  | "appMissing"
  | "appAmbiguous"
  | "endpointMissing"
  | "endpointDefault"
  | "endpointShared";

export type RestoredRoute = {
  processId: number | null;
  endpointId: string;
  label: string;
  issues: RouteRestoreIssue[];
  /** File name of the remembered application, for the note. */
  appName: string;
};

export type RestoredRoutedPlan = {
  routes: RestoredRoute[];
  microphoneEndpointId: string;
  microphoneMissing: boolean;
};

/** Windows paths compare case-insensitively and with either separator. */
function sameImagePath(left: string, right: string): boolean {
  const normalize = (value: string) => value.trim().replace(/\//g, "\\").toLowerCase();
  return Boolean(left.trim()) && normalize(left) === normalize(right);
}

export function appNameFromImagePath(imagePath: string): string {
  const parts = imagePath.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? "";
}

export function describeRoutedPlan(plan: DescribablePlan): SavedRoutedPlan {
  return {
    schemaVersion: ROUTED_PLAN_SCHEMA_VERSION,
    routes: plan.routes.slice(0, MAX_ROUTES).map((route) => ({
      appImagePath: route.application.imagePath,
      endpointId: route.endpointId,
      label: route.label.slice(0, MAX_LABEL),
    })),
    microphoneEndpointId: plan.microphone?.endpointId ?? "",
  };
}

/** Reads a stored plan, or `null` for anything missing, foreign or malformed. */
export function parseSavedRoutedPlan(raw: string | null | undefined): SavedRoutedPlan | null {
  if (!raw) return null;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const candidate = value as Record<string, unknown>;
  if (candidate.schemaVersion !== ROUTED_PLAN_SCHEMA_VERSION) return null;
  if (!Array.isArray(candidate.routes) || candidate.routes.length < 1 || candidate.routes.length > MAX_ROUTES) {
    return null;
  }
  const routes: SavedRoutedRoute[] = [];
  for (const entry of candidate.routes) {
    if (typeof entry !== "object" || entry === null) return null;
    const route = entry as Record<string, unknown>;
    if (
      typeof route.appImagePath !== "string"
      || typeof route.endpointId !== "string"
      || typeof route.label !== "string"
    ) {
      return null;
    }
    routes.push({
      appImagePath: route.appImagePath,
      endpointId: route.endpointId,
      label: route.label.slice(0, MAX_LABEL),
    });
  }
  const microphone = candidate.microphoneEndpointId;
  if (typeof microphone !== "string") return null;
  return { schemaVersion: ROUTED_PLAN_SCHEMA_VERSION, routes, microphoneEndpointId: microphone };
}

/**
 * Rebuilds route drafts against the current inventory. A route that does not
 * match keeps whatever did match and reports why, so the UI can show it
 * instead of dropping it. The guards of the editor hold here too: a default
 * endpoint is never restored, and no endpoint is restored into two routes.
 */
export function restoreRoutedPlan(saved: SavedRoutedPlan, inventory: RestoreInventory): RestoredRoutedPlan {
  const endpointIds = new Set(inventory.endpointIds);
  const defaultEndpointIds = new Set(inventory.defaultEndpointIds);
  const claimedEndpoints = new Set<string>();
  const routes = saved.routes.slice(0, MAX_ROUTES).map((route): RestoredRoute => {
    const issues: RouteRestoreIssue[] = [];
    const matches = inventory.applications.filter((application) => (
      sameImagePath(route.appImagePath, application.imagePath)
    ));
    let processId: number | null = null;
    if (matches.length === 1) {
      processId = matches[0]?.processId ?? null;
    } else {
      issues.push(matches.length === 0 ? "appMissing" : "appAmbiguous");
    }
    let endpointId = "";
    if (!route.endpointId || !endpointIds.has(route.endpointId)) {
      issues.push("endpointMissing");
    } else if (defaultEndpointIds.has(route.endpointId)) {
      issues.push("endpointDefault");
    } else if (claimedEndpoints.has(route.endpointId)) {
      issues.push("endpointShared");
    } else {
      endpointId = route.endpointId;
      claimedEndpoints.add(endpointId);
    }
    return {
      processId,
      endpointId,
      label: route.label.slice(0, MAX_LABEL),
      issues,
      appName: appNameFromImagePath(route.appImagePath),
    };
  });
  const microphoneAvailable = Boolean(saved.microphoneEndpointId)
    && inventory.inputIds.includes(saved.microphoneEndpointId);
  return {
    routes,
    microphoneEndpointId: microphoneAvailable ? saved.microphoneEndpointId : "",
    microphoneMissing: Boolean(saved.microphoneEndpointId) && !microphoneAvailable,
  };
}

/**
 * Shown on every restored route whose app matched. The match is by
 * executable path, and one path can belong to several apps (a shared
 * `msedgewebview2.exe`, a browser hosting several meetings, a launcher that
 * moved to a new version folder), so the user confirms it before Validate.
 */
export const ROUTED_RESTORE_CONFIRM_NOTE = "กู้คืนจากครั้งก่อน · ตรวจว่าเป็นแอปที่ถูกต้อง";

/** Thai note for a restored route: confirm the app, and what to pick again. */
export function routeRestoreNote(route: Pick<RestoredRoute, "issues" | "appName">): string {
  const appMatched = !route.issues.includes("appMissing") && !route.issues.includes("appAmbiguous");
  const confirm = appMatched ? ROUTED_RESTORE_CONFIRM_NOTE : null;
  if (route.issues.length === 0) return ROUTED_RESTORE_CONFIRM_NOTE;
  const reasons: string[] = [];
  if (route.issues.includes("appMissing")) {
    reasons.push(route.appName ? `ไม่พบแอปเดิม (${route.appName})` : "ไม่พบแอปเดิม");
  }
  if (route.issues.includes("appAmbiguous")) {
    reasons.push(route.appName ? `พบแอป ${route.appName} หลายรายการ` : "พบแอปเดิมหลายรายการ");
  }
  if (route.issues.includes("endpointMissing")) reasons.push("ไม่พบอุปกรณ์เสียงเดิม");
  if (route.issues.includes("endpointDefault")) reasons.push("อุปกรณ์เสียงเดิมเป็นอุปกรณ์เริ่มต้นของระบบแล้ว");
  if (route.issues.includes("endpointShared")) reasons.push("อุปกรณ์เสียงเดิมถูกใช้ในเส้นทางอื่นแล้ว");
  const repick = `${reasons.join(" · ")} — เลือกใหม่`;
  return confirm ? `${confirm} · ${repick}` : repick;
}

/** The parts of a route draft the restore guard reads. */
export type RestoreGuardDraft = {
  processId: number | null;
  endpointId: string;
  label: string;
};

/**
 * Whether a remembered plan may replace the current drafts. Only a blank
 * editor is replaced: anything the user already picked or typed wins, and a
 * running routed recording is never touched.
 */
export function canRestoreOver(
  drafts: readonly RestoreGuardDraft[],
  microphoneEndpointId: string,
  routedActive: boolean,
): boolean {
  if (routedActive || microphoneEndpointId) return false;
  return drafts.every((draft) => draft.processId === null && !draft.endpointId && !draft.label);
}

/**
 * The label a draft gets when its app changes. A fresh route follows the
 * app's name; a restored label is the user's own text, so it stays until
 * the user edits the label itself.
 */
export function labelAfterAppChange(
  draft: { label: string; restored?: boolean },
  appDefaultLabel: string,
): string {
  return draft.restored && draft.label ? draft.label : appDefaultLabel;
}

export const ROUTED_MICROPHONE_RESTORE_NOTE = "ไม่พบไมโครโฟนเดิม — เลือกใหม่";

/** The subset of `Storage` used here, so tests can pass a fake. */
export type PlanStorage = Pick<Storage, "getItem" | "setItem">;

function defaultStorage(): PlanStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** Saves a validated plan. Storage failure only loses the convenience. */
export function saveRoutedPlan(plan: DescribablePlan, storage: PlanStorage | null = defaultStorage()): boolean {
  if (!storage) return false;
  try {
    storage.setItem(ROUTED_PLAN_STORAGE_KEY, JSON.stringify(describeRoutedPlan(plan)));
    return true;
  } catch {
    return false;
  }
}

export function loadRoutedPlan(storage: PlanStorage | null = defaultStorage()): SavedRoutedPlan | null {
  if (!storage) return null;
  try {
    return parseSavedRoutedPlan(storage.getItem(ROUTED_PLAN_STORAGE_KEY));
  } catch {
    return null;
  }
}
