import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { channelLabelForMeeting, parseMeetLink } from "../src/lib/meetLink.ts";

// Spec: docs/specs/2026-12-08-google-meet-local-capture-spec.md (candidate; no requirement id assigned yet)

const accepted = (input) => {
  const result = parseMeetLink(input);
  assert.equal(result.ok, true, input);
  return result.link;
};

test("accepts the documented code format with or without a scheme", () => {
  for (const input of [
    "https://meet.google.com/abc-defg-hij",
    "meet.google.com/abc-defg-hij",
    "  https://MEET.google.com/abc-defg-hij/  ",
  ]) {
    assert.deepEqual(accepted(input), { code: "abc-defg-hij", url: "https://meet.google.com/abc-defg-hij" });
  }
});

test("drops a query or fragment and keeps only the plain link", () => {
  assert.equal(accepted("https://meet.google.com/abc-defg-hij?authuser=1&pli=1").url, "https://meet.google.com/abc-defg-hij");
  assert.equal(accepted("meet.google.com/abc-defg-hij#x").url, "https://meet.google.com/abc-defg-hij");
});

test("rejects look-alike hosts, other schemes and malformed codes", () => {
  for (const input of [
    "https://meet.google.com.evil.example/abc-defg-hij",
    "https://evil.example/meet.google.com/abc-defg-hij",
    "https://meet-google.com/abc-defg-hij",
    "http://meet.google.com/abc-defg-hij",
    "javascript://meet.google.com/abc-defg-hij",
    "https://user@meet.google.com/abc-defg-hij",
    "https://meet.google.com:8443/abc-defg-hij",
    "https://meet.google.com/abc-defg-hij/extra",
    "https://meet.google.com/ABC-DEFG-HIJ",
    "https://meet.google.com/abcdefghij",
    "https://meet.google.com/abc-defg-hi",
    "https://meet.google.com/",
    "https://meet.google.com",
    "abc-defg-hij",
  ]) {
    assert.deepEqual(parseMeetLink(input), { ok: false, reason: "not_meet_link" }, input);
  }
});

test("empty input is reported as empty, not as an error", () => {
  for (const input of ["", "   ", null, undefined]) {
    assert.deepEqual(parseMeetLink(input), { ok: false, reason: "empty" });
  }
});

test("channel labels apply only when a Meet link is set and never name a person", () => {
  assert.equal(channelLabelForMeeting("system", true), "Meet (เสียงระบบ)");
  assert.equal(channelLabelForMeeting("mic", true), "คุณ");
  assert.equal(channelLabelForMeeting("file", true), null);
  assert.equal(channelLabelForMeeting("system", false), null);
  assert.equal(channelLabelForMeeting("mic", false), null);
});

// Shared with src-tauri/src/meet_link.rs so the two parsers cannot drift apart.
const vectors = JSON.parse(readFileSync(new URL("./fixtures/meetLinkVectors.json", import.meta.url), "utf8"));

test("shared vectors: accept/reject and normalized code match the Rust parser's expectations", () => {
  assert.ok(vectors.length > 20);
  for (const { name, input, code } of vectors) {
    const result = parseMeetLink(input);
    if (code === null) {
      assert.equal(result.ok, false, name);
    } else {
      assert.equal(result.ok, true, name);
      assert.equal(result.link.code, code, name);
      assert.equal(result.link.url, "https://meet.google.com/" + code, name);
    }
  }
});
