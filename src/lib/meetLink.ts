// Spec: docs/specs/2026-12-08-google-meet-local-capture-spec.md (candidate; no requirement id assigned yet)
/**
 * Google Meet link handling for local capture.
 *
 * FUNG never opens, joins or contacts a Meet link: it is text that names the
 * meeting a local recording belongs to. The check below is by shape only, so
 * a look-alike host or another scheme cannot pass as a Meet link.
 *
 * Kept free of `tauri.ts` and React so it can be tested directly. The Rust
 * twin is `meet_link.rs`; both must accept and reject the same inputs.
 */

const CODE = /^[a-z]{3}-[a-z]{4}-[a-z]{3}$/;

export type MeetLink = { code: string; url: string };

export type MeetLinkResult =
  | { ok: true; link: MeetLink }
  | { ok: false; reason: "empty" | "not_meet_link" };

/** A Meet link is exactly one `meet.google.com/xxx-xxxx-xxx` path; a query or fragment is dropped. */
export function parseMeetLink(input: string | null | undefined): MeetLinkResult {
  const text = (input ?? "").trim();
  if (text === "") return { ok: false, reason: "empty" };

  let rest = text;
  const scheme = /^([a-z][a-z0-9+.-]*):\/\//i.exec(rest);
  if (scheme) {
    if (scheme[1].toLowerCase() !== "https") return { ok: false, reason: "not_meet_link" };
    rest = rest.slice(scheme[0].length);
  }

  const cut = rest.search(/[?#]/);
  if (cut >= 0) rest = rest.slice(0, cut);
  if (rest.endsWith("/")) rest = rest.slice(0, -1);

  const slash = rest.indexOf("/");
  if (slash < 0) return { ok: false, reason: "not_meet_link" };
  const host = rest.slice(0, slash).toLowerCase();
  const code = rest.slice(slash + 1);
  // No credentials, port or extra path segments: only the plain host and one code.
  if (host !== "meet.google.com" || !CODE.test(code)) return { ok: false, reason: "not_meet_link" };

  return { ok: true, link: { code, url: "https://meet.google.com/" + code } };
}

/**
 * Label for a transcript segment's capture channel. With a Meet link the system
 * channel is the call audio and the microphone is the user. These name where the
 * audio was captured; they never name a person.
 */
export function channelLabelForMeeting(channel: string, hasMeetLink: boolean): string | null {
  if (!hasMeetLink) return null;
  if (channel === "system") return "Meet (เสียงระบบ)";
  if (channel === "mic") return "คุณ";
  return null;
}
