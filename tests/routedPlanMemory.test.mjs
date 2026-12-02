// #129: the routed plan survives a restart, re-validated against the current inventory.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  appNameFromImagePath,
  describeRoutedPlan,
  loadRoutedPlan,
  parseSavedRoutedPlan,
  restoreRoutedPlan,
  canRestoreOver,
  labelAfterAppChange,
  ROUTED_RESTORE_CONFIRM_NOTE,
  routeRestoreNote,
  ROUTED_PLAN_SCHEMA_VERSION,
  ROUTED_PLAN_STORAGE_KEY,
  saveRoutedPlan,
} from "../src/lib/routedPlanMemory.ts";

const ZOOM = "C:\\Program Files\\Zoom\\bin\\Zoom.exe";
const SPOTIFY = "C:\\Users\\u\\AppData\\Roaming\\Spotify\\Spotify.exe";

function identity(pid, imagePath) {
  return {
    pid,
    parentPid: 4,
    creationFiletime: "133000000000000000",
    imagePath,
    imageVolumeSerial: 1,
    imageFileId: `file-${pid}`,
  };
}

const validatedPlan = {
  policyVersion: 1,
  routes: [
    { sourceId: "s-1", label: "Zoom call", endpointId: "out-a", application: identity(4100, ZOOM), allowedChildren: [] },
    { sourceId: "s-2", label: "Music", endpointId: "out-b", application: identity(4200, SPOTIFY), allowedChildren: [] },
  ],
  microphone: { sourceId: "s-3", label: "ไมโครโฟน", endpointId: "mic-1" },
};

function fakeStorage() {
  const values = new Map();
  return {
    values,
    getItem: (key) => (values.has(key) ? values.get(key) : null),
    setItem: (key, value) => values.set(key, String(value)),
  };
}

const inventory = {
  applications: [
    { processId: 9100, imagePath: ZOOM.toLowerCase() },
    { processId: 9200, imagePath: SPOTIFY },
  ],
  endpointIds: ["out-a", "out-b", "out-c"],
  defaultEndpointIds: ["out-default"],
  inputIds: ["mic-1"],
};

test("the stored description keeps only app identity, endpoint, label, microphone and version", () => {
  const saved = describeRoutedPlan(validatedPlan);
  assert.deepEqual(saved, {
    schemaVersion: ROUTED_PLAN_SCHEMA_VERSION,
    routes: [
      { appImagePath: ZOOM, endpointId: "out-a", label: "Zoom call" },
      { appImagePath: SPOTIFY, endpointId: "out-b", label: "Music" },
    ],
    microphoneEndpointId: "mic-1",
  });
  const text = JSON.stringify(saved);
  for (const forbidden of ["4100", "4200", "s-1", "s-3", "pid", "sourceId", "creationFiletime"]) {
    assert.ok(!text.includes(forbidden), `stored plan must not contain ${forbidden}`);
  }
});

test("save and load round-trip through storage under a versioned key", () => {
  const storage = fakeStorage();
  assert.equal(saveRoutedPlan(validatedPlan, storage), true);
  assert.ok(storage.values.has(ROUTED_PLAN_STORAGE_KEY));
  assert.deepEqual(loadRoutedPlan(storage), describeRoutedPlan(validatedPlan));
  assert.equal(loadRoutedPlan(null), null);
  assert.equal(saveRoutedPlan(validatedPlan, null), false);
  const throwing = { getItem() { throw new Error("blocked"); }, setItem() { throw new Error("full"); } };
  assert.equal(saveRoutedPlan(validatedPlan, throwing), false);
  assert.equal(loadRoutedPlan(throwing), null);
});

test("malformed, foreign or future plans are ignored", () => {
  assert.equal(parseSavedRoutedPlan(null), null);
  assert.equal(parseSavedRoutedPlan("not json"), null);
  assert.equal(parseSavedRoutedPlan(JSON.stringify({ schemaVersion: 2, routes: [], microphoneEndpointId: "" })), null);
  assert.equal(parseSavedRoutedPlan(JSON.stringify({ schemaVersion: 1, routes: [], microphoneEndpointId: "" })), null);
  const three = Array.from({ length: 3 }, () => ({ appImagePath: ZOOM, endpointId: "x", label: "x" }));
  assert.equal(parseSavedRoutedPlan(JSON.stringify({ schemaVersion: 1, routes: three, microphoneEndpointId: "" })), null);
  assert.equal(parseSavedRoutedPlan(JSON.stringify({ schemaVersion: 1, routes: [{ appImagePath: 1 }], microphoneEndpointId: "" })), null);
  const longLabel = parseSavedRoutedPlan(JSON.stringify({
    schemaVersion: 1,
    routes: [{ appImagePath: ZOOM, endpointId: "out-a", label: "x".repeat(90) }],
    microphoneEndpointId: "",
  }));
  assert.equal(longLabel?.routes[0]?.label.length, 64);
});

test("routes match by executable path, not by the PID of the previous launch", () => {
  const restored = restoreRoutedPlan(describeRoutedPlan(validatedPlan), inventory);
  assert.deepEqual(restored.routes.map((route) => [route.processId, route.endpointId, route.label, route.issues]), [
    [9100, "out-a", "Zoom call", []],
    [9200, "out-b", "Music", []],
  ]);
  assert.equal(restored.microphoneEndpointId, "mic-1");
  assert.equal(restored.microphoneMissing, false);
  assert.equal(
    routeRestoreNote(restored.routes[0]),
    "กู้คืนจากครั้งก่อน · ตรวจว่าเป็นแอปที่ถูกต้อง",
    "a matched app is still confirmed: one executable path can be several apps",
  );
});

test("an unmatched route is kept with a Thai note instead of being dropped", () => {
  const restored = restoreRoutedPlan(describeRoutedPlan(validatedPlan), {
    ...inventory,
    applications: [{ processId: 9200, imagePath: SPOTIFY }],
    endpointIds: ["out-b"],
    inputIds: [],
  });
  assert.equal(restored.routes.length, 2);
  const [zoom, spotify] = restored.routes;
  assert.equal(zoom.processId, null);
  assert.equal(zoom.endpointId, "");
  assert.equal(zoom.label, "Zoom call", "the label is kept so the user does not retype it");
  assert.deepEqual(zoom.issues, ["appMissing", "endpointMissing"]);
  assert.equal(routeRestoreNote(zoom), "ไม่พบแอปเดิม (Zoom.exe) · ไม่พบอุปกรณ์เสียงเดิม — เลือกใหม่");
  assert.deepEqual(spotify.issues, []);
  assert.equal(restored.microphoneEndpointId, "");
  assert.equal(restored.microphoneMissing, true);
});

test("an app with several matching processes is not guessed", () => {
  const restored = restoreRoutedPlan(describeRoutedPlan(validatedPlan), {
    ...inventory,
    applications: [...inventory.applications, { processId: 9101, imagePath: ZOOM }],
  });
  assert.equal(restored.routes[0].processId, null);
  assert.deepEqual(restored.routes[0].issues, ["appAmbiguous"]);
  assert.match(routeRestoreNote(restored.routes[0]), /หลายรายการ — เลือกใหม่$/);
});

test("a default endpoint and an endpoint shared between routes are never restored", () => {
  const shared = {
    schemaVersion: 1,
    routes: [
      { appImagePath: ZOOM, endpointId: "out-a", label: "A" },
      { appImagePath: SPOTIFY, endpointId: "out-a", label: "B" },
    ],
    microphoneEndpointId: "",
  };
  const restoredShared = restoreRoutedPlan(shared, inventory);
  assert.equal(restoredShared.routes[0].endpointId, "out-a");
  assert.equal(restoredShared.routes[1].endpointId, "");
  assert.deepEqual(restoredShared.routes[1].issues, ["endpointShared"]);

  const becameDefault = restoreRoutedPlan(describeRoutedPlan(validatedPlan), {
    ...inventory,
    defaultEndpointIds: ["out-a"],
  });
  assert.equal(becameDefault.routes[0].endpointId, "");
  assert.deepEqual(becameDefault.routes[0].issues, ["endpointDefault"]);
  assert.equal(
    routeRestoreNote(becameDefault.routes[0]),
    `${ROUTED_RESTORE_CONFIRM_NOTE} · อุปกรณ์เสียงเดิมเป็นอุปกรณ์เริ่มต้นของระบบแล้ว — เลือกใหม่`,
  );
  assert.equal(restoredShared.microphoneMissing, false, "no remembered microphone is not a missing one");
});

test("the app name for notes comes from either path separator", () => {
  assert.equal(appNameFromImagePath(ZOOM), "Zoom.exe");
  assert.equal(appNameFromImagePath("/usr/bin/app"), "app");
  assert.equal(appNameFromImagePath(""), "");
});

test("the Live workspace saves only after validation and never starts a restored plan", () => {
  const source = readFileSync(new URL("../src/components/desktop/LiveWorkspace.tsx", import.meta.url), "utf8");
  const validate = source.slice(source.indexOf("const validateRoutePlan"), source.indexOf("const startRoutedCapture"));
  assert.match(validate, /setRouteValidationPlanKey\(planKey\);[\s\S]*saveRoutedPlan\(plan\)/);
  assert.equal((source.match(/saveRoutedPlan\(/g) ?? []).length, 1, "the plan is saved in one place");

  const restoreStart = source.indexOf("routedPlanRestoreAttemptedRef.current) return;");
  assert.ok(restoreStart > 0, "the restore effect must exist");
  const restore = source.slice(restoreStart, source.indexOf("useEffect(", restoreStart));
  assert.doesNotMatch(restore, /captureRouteStart|captureRouteValidate|startRoutedCapture|validateRoutePlan/);
  assert.match(restore, /setRouteValidation\(null\)/, "a restored plan starts unvalidated");
  assert.match(restore, /if \(routedActive\) return;/, "an active routed recording is never overwritten");
  assert.match(restore, /crypto\.randomUUID\(\)/, "restored drafts get fresh single-use source ids");
});

test("a restore never overwrites drafts the user already edited", () => {
  const blank = { processId: null, endpointId: "", label: "" };
  assert.equal(canRestoreOver([], "", false), true);
  assert.equal(canRestoreOver([blank], "", false), true);
  assert.equal(canRestoreOver([blank, { ...blank, processId: 41 }], "", false), false);
  assert.equal(canRestoreOver([{ ...blank, endpointId: "out-a" }], "", false), false);
  assert.equal(canRestoreOver([{ ...blank, label: "M" }], "", false), false);
  assert.equal(canRestoreOver([blank], "mic-1", false), false, "a chosen microphone is an edit");
  assert.equal(canRestoreOver([blank], "", true), false, "a running routed recording is never replaced");
});

test("a restored label survives re-picking the app; a fresh route follows the app name", () => {
  assert.equal(labelAfterAppChange({ label: "Zoom call", restored: true }, "Teams.exe"), "Zoom call");
  assert.equal(labelAfterAppChange({ label: "", restored: true }, "Teams.exe"), "Teams.exe");
  assert.equal(labelAfterAppChange({ label: "Zoom" }, "Teams.exe"), "Teams.exe");
});
