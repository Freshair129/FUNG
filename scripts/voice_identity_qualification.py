"""Pure scoring logic for the P2 voice identity model qualification.

This module has no third-party dependencies so it can be tested in CI without
models or audio. The runner in ``qualify_voice_identity.py`` loads audio and
models and passes plain lists of floats to the functions here.

Protocol: docs/ai-system/2026-12-01-voice-identity-qualification-protocol.md
"""

from __future__ import annotations

import hashlib
import json
import math
import re
from dataclasses import dataclass
from typing import Iterable, Mapping, Sequence

MANIFEST_VERSION = 1
ARTIFACT_VERSION = 1
SPEAKER_CODE = re.compile(r"^spk-\d{2}$")
ITEM_ID = re.compile(r"^[a-z0-9][a-z0-9-]{0,63}$")
FULL_REVISION = re.compile(r"^[0-9a-f]{40}$")
SPLITS = ("enrollment", "calibration", "test")
REQUIRED_CONDITIONS = ("thai", "code_switch", "system_channel", "shared_mic", "overlap")
MIN_SPEAKERS = 3
MAX_SPEAKERS = 5
MIN_ENROLLMENT_CLIPS = 3
WRONG_NAME_GATE = 0.01
# Below this many suggestions a 0-1% wrong-name rate says almost nothing
# (Wilson upper bound at 0/30 is about 11%), so the gate reports inconclusive.
MIN_SUGGESTIONS = 30
_SHA256 = re.compile(r"^[0-9a-f]{64}$")
CANDIDATES = {
    "C1": "pyannote/wespeaker-voxceleb-resnet34-LM",
    "C2": "speechbrain/spkrec-ecapa-voxceleb",
}

_MANIFEST_KEYS = {"version", "corpusId", "speakers", "items"}
_SPEAKER_KEYS = {"code", "inGallery", "consent"}
_CONSENT_KEYS = {"ref", "signedOn", "withdrawn"}
_ITEM_KEYS = {"id", "split", "audio", "speaker", "reference", "conditions"}
_DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


class QualificationError(ValueError):
    """Raised when inputs would make the qualification result invalid."""


# --------------------------------------------------------------------------
# Corpus manifest
# --------------------------------------------------------------------------


def _relative_path_problem(value: object) -> str | None:
    if not isinstance(value, str) or not value:
        return "must be a non-empty relative path"
    normalized = value.replace("\\", "/")
    if normalized.startswith("/") or re.match(r"^[A-Za-z]:", normalized):
        return "must be relative to the corpus root"
    if any(part == ".." for part in normalized.split("/")):
        return "must not leave the corpus root"
    return None


def validate_manifest(manifest: Mapping) -> list[str]:
    """Return every problem with a corpus manifest; an empty list means valid.

    The manifest holds speaker codes only. Real names, notes and any other
    keys are rejected so they cannot leak into results.
    """
    problems: list[str] = []
    if not isinstance(manifest, Mapping):
        return ["manifest must be a JSON object"]
    extra = set(manifest) - _MANIFEST_KEYS
    if extra:
        problems.append(f"manifest has unknown keys: {sorted(extra)}")
    if manifest.get("version") != MANIFEST_VERSION:
        problems.append(f"manifest version must be {MANIFEST_VERSION}")
    corpus_id = manifest.get("corpusId")
    if not isinstance(corpus_id, str) or not ITEM_ID.match(corpus_id):
        problems.append("corpusId must be a lowercase id")

    speakers = manifest.get("speakers")
    if not isinstance(speakers, list):
        return problems + ["speakers must be a list"]
    codes: dict[str, bool] = {}
    for index, speaker in enumerate(speakers):
        where = f"speakers[{index}]"
        if not isinstance(speaker, Mapping):
            problems.append(f"{where} must be an object")
            continue
        extra = set(speaker) - _SPEAKER_KEYS
        if extra:
            problems.append(f"{where} has unknown keys (no names allowed): {sorted(extra)}")
        code = speaker.get("code")
        if not isinstance(code, str) or not SPEAKER_CODE.match(code):
            problems.append(f"{where}.code must look like spk-01")
            continue
        if code in codes:
            problems.append(f"{where}.code {code} is duplicated")
            continue
        if not isinstance(speaker.get("inGallery"), bool):
            problems.append(f"{code}.inGallery must be true or false")
        codes[code] = speaker.get("inGallery") is True
        consent = speaker.get("consent")
        if not isinstance(consent, Mapping):
            problems.append(f"{code} has no consent record")
            continue
        extra = set(consent) - _CONSENT_KEYS
        if extra:
            problems.append(f"{code}.consent has unknown keys: {sorted(extra)}")
        ref = consent.get("ref")
        if not isinstance(ref, str) or not ITEM_ID.match(ref):
            problems.append(f"{code}.consent.ref must be an id of the signed form")
        signed = consent.get("signedOn")
        if not isinstance(signed, str) or not _DATE.match(signed):
            problems.append(f"{code}.consent.signedOn must be YYYY-MM-DD")
        if consent.get("withdrawn") is not False:
            problems.append(f"{code} consent is withdrawn or unknown; remove this speaker's data")

    if not MIN_SPEAKERS <= len(codes) <= MAX_SPEAKERS:
        problems.append(f"corpus needs {MIN_SPEAKERS}-{MAX_SPEAKERS} speakers, found {len(codes)}")
    if codes and all(codes.values()):
        problems.append("at least one speaker must be outside the gallery (inGallery false)")
    if codes and not any(codes.values()):
        problems.append("at least one speaker must be in the gallery")

    items = manifest.get("items")
    if not isinstance(items, list):
        return problems + ["items must be a list"]
    seen_ids: set[str] = set()
    seen_paths: dict[str, str] = {}
    enrollment_count = {code: 0 for code in codes}
    conditions: set[str] = set()
    split_count = {split: 0 for split in SPLITS}
    for index, item in enumerate(items):
        where = f"items[{index}]"
        if not isinstance(item, Mapping):
            problems.append(f"{where} must be an object")
            continue
        extra = set(item) - _ITEM_KEYS
        if extra:
            problems.append(f"{where} has unknown keys: {sorted(extra)}")
        item_id = item.get("id")
        if not isinstance(item_id, str) or not ITEM_ID.match(item_id):
            problems.append(f"{where}.id must be a lowercase id")
        elif item_id in seen_ids:
            problems.append(f"{where}.id {item_id} is duplicated")
        else:
            seen_ids.add(item_id)
            where = item_id
        split = item.get("split")
        if split not in SPLITS:
            problems.append(f"{where}.split must be one of {list(SPLITS)}")
            continue
        split_count[split] += 1
        for field in ("audio", "reference"):
            value = item.get(field)
            if not isinstance(value, str) or _relative_path_problem(value):
                continue
            key = "/".join(p for p in value.replace("\\", "/").lower().split("/") if p not in ("", "."))
            if key in seen_paths:
                problems.append(f"{where}.{field} reuses a file already used by {seen_paths[key]}")
            else:
                seen_paths[key] = str(where)
        path_problem = _relative_path_problem(item.get("audio"))
        if path_problem:
            problems.append(f"{where}.audio {path_problem}")
        if split == "enrollment":
            speaker = item.get("speaker")
            if not isinstance(speaker, str) or speaker not in codes:
                problems.append(f"{where}.speaker must be a listed speaker code")
            elif not codes[speaker]:
                problems.append(f"{where}: {speaker} is outside the gallery and must not be enrolled")
            else:
                enrollment_count[speaker] += 1
            if "reference" in item or "conditions" in item:
                problems.append(f"{where}: enrollment clips take no reference or conditions")
        else:
            if "speaker" in item:
                problems.append(f"{where}: meeting items take no single speaker")
            ref_problem = _relative_path_problem(item.get("reference"))
            if ref_problem:
                problems.append(f"{where}.reference {ref_problem}")
            item_conditions = item.get("conditions", [])
            if not isinstance(item_conditions, list) or not all(
                c in REQUIRED_CONDITIONS for c in item_conditions
            ):
                problems.append(f"{where}.conditions must use {list(REQUIRED_CONDITIONS)}")
            else:
                conditions.update(item_conditions)

    for code, in_gallery in codes.items():
        if in_gallery and enrollment_count[code] < MIN_ENROLLMENT_CLIPS:
            problems.append(
                f"{code} needs at least {MIN_ENROLLMENT_CLIPS} enrollment clips, has {enrollment_count[code]}"
            )
    for split in ("calibration", "test"):
        if split_count[split] == 0:
            problems.append(f"corpus has no {split} meetings")
    missing = [c for c in REQUIRED_CONDITIONS if c not in conditions]
    if missing:
        problems.append(f"calibration/test meetings do not cover conditions: {missing}")
    return problems


def gallery_codes(manifest: Mapping) -> list[str]:
    return sorted(s["code"] for s in manifest["speakers"] if s["inGallery"])


# --------------------------------------------------------------------------
# Reference annotation and diarization turns
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class Turn:
    key: str
    start_ms: int
    end_ms: int


def parse_rttm(text: str, known_codes: Iterable[str]) -> list[Turn]:
    """Parse reference RTTM ``SPEAKER`` lines into turns labelled by speaker code.

    Speakers not in ``known_codes`` are kept as ``"other"`` so that unlisted
    voices make a cluster impure instead of silently vanishing.
    """
    known = set(known_codes)
    turns: list[Turn] = []
    for number, line in enumerate(text.splitlines(), start=1):
        fields = line.split()
        if not fields or fields[0].startswith("#"):
            continue
        if fields[0] != "SPEAKER" or len(fields) < 8:
            raise QualificationError(f"RTTM line {number} is not a SPEAKER line")
        try:
            start = float(fields[3])
            duration = float(fields[4])
        except ValueError as error:
            raise QualificationError(f"RTTM line {number} has a bad time") from error
        if not math.isfinite(start + duration) or start < 0 or duration <= 0:
            raise QualificationError(f"RTTM line {number} has a bad time")
        label = fields[7] if fields[7] in known else "other"
        start_ms = round(start * 1000)
        turns.append(Turn(label, start_ms, start_ms + round(duration * 1000)))
    return turns


def turns_from_diarization(payload: Mapping) -> list[Turn]:
    """Read the JSON printed by ``scripts/diarize.py``."""
    turns = payload.get("turns") if isinstance(payload, Mapping) else None
    if not isinstance(turns, list):
        raise QualificationError("diarization output has no turns list")
    result = []
    for index, turn in enumerate(turns):
        try:
            start, end, key = int(turn["startMs"]), int(turn["endMs"]), str(turn["speakerKey"])
        except (KeyError, TypeError, ValueError) as error:
            raise QualificationError(f"diarization turn {index} is malformed") from error
        if end > start >= 0:
            result.append(Turn(key, start, end))
    return result


def _merge(spans: list[tuple[int, int]]) -> list[tuple[int, int]]:
    merged: list[tuple[int, int]] = []
    for start, end in sorted(spans):
        if merged and start <= merged[-1][1]:
            merged[-1] = (merged[-1][0], max(merged[-1][1], end))
        else:
            merged.append((start, end))
    return merged


def _subtract(spans: list[tuple[int, int]], cut: list[tuple[int, int]]) -> list[tuple[int, int]]:
    result: list[tuple[int, int]] = []
    for start, end in spans:
        pieces = [(start, end)]
        for c_start, c_end in cut:
            next_pieces = []
            for p_start, p_end in pieces:
                if c_end <= p_start or c_start >= p_end:
                    next_pieces.append((p_start, p_end))
                    continue
                if c_start > p_start:
                    next_pieces.append((p_start, c_start))
                if c_end < p_end:
                    next_pieces.append((c_end, p_end))
            pieces = next_pieces
        result.extend(pieces)
    return result


def non_overlap_spans(turns: Sequence[Turn], key: str, min_ms: int = 1000) -> list[tuple[int, int]]:
    """Spans where only ``key`` speaks, at least ``min_ms`` long, in time order."""
    own = _merge([(t.start_ms, t.end_ms) for t in turns if t.key == key])
    others = _merge([(t.start_ms, t.end_ms) for t in turns if t.key != key])
    return [(s, e) for s, e in _subtract(own, others) if e - s >= min_ms]


def cluster_truth(
    spans: Sequence[tuple[int, int]], reference: Sequence[Turn], purity: float = 0.8
) -> str | None:
    """Speaker that covers at least ``purity`` of the spans, else ``None``.

    ``None`` marks an impure cluster. Reference overlap between two people
    inside a span counts for both, so it lowers purity. ``"other"`` (a voice
    not in the manifest) is returned like any code and scores as out of
    gallery.
    """
    totals: dict[str, int] = {}
    for start, end in spans:
        for turn in reference:
            amount = min(end, turn.end_ms) - max(start, turn.start_ms)
            if amount > 0:
                totals[turn.key] = totals.get(turn.key, 0) + amount
    covered = sum(e - s for s, e in spans)
    if covered <= 0 or not totals:
        return None
    best = max(sorted(totals), key=lambda k: totals[k])
    others = sum(v for k, v in totals.items() if k != best)
    if totals[best] / covered < purity or others / covered > 1 - purity:
        return None
    return best


# --------------------------------------------------------------------------
# Embeddings, templates and decisions
# --------------------------------------------------------------------------


def l2_normalize(vector: Sequence[float]) -> list[float]:
    values = [float(v) for v in vector]
    if not values or not all(math.isfinite(v) for v in values):
        raise QualificationError("embedding is empty or not finite")
    norm = math.sqrt(sum(v * v for v in values))
    if norm == 0:
        raise QualificationError("embedding has zero norm")
    return [v / norm for v in values]


def cosine(a: Sequence[float], b: Sequence[float]) -> float:
    if len(a) != len(b):
        raise QualificationError(f"embedding dimension mismatch: {len(a)} vs {len(b)}")
    return sum(x * y for x, y in zip(l2_normalize(a), l2_normalize(b)))


def build_template(vectors: Sequence[Sequence[float]]) -> list[float]:
    """Mean of L2-normalized enrollment embeddings, normalized again."""
    if not vectors:
        raise QualificationError("template needs at least one embedding")
    normalized = [l2_normalize(v) for v in vectors]
    dimension = len(normalized[0])
    if any(len(v) != dimension for v in normalized):
        raise QualificationError("enrollment embeddings have mixed dimensions")
    return l2_normalize([sum(column) / len(normalized) for column in zip(*normalized)])


@dataclass(frozen=True)
class Policy:
    threshold: float
    margin: float


def decide(scores: Mapping[str, float], policy: Policy) -> str | None:
    """Suggest the top speaker only if it clears the threshold and the margin."""
    if not scores:
        return None
    ranked = sorted(scores.items(), key=lambda item: (-item[1], item[0]))
    top_code, top_score = ranked[0]
    second = ranked[1][1] if len(ranked) > 1 else -1.0
    if top_score >= policy.threshold and top_score - second >= policy.margin:
        return top_code
    return None


@dataclass(frozen=True)
class ClusterItem:
    """One diarization cluster from a calibration or test meeting.

    ``truth`` is a gallery code, a non-gallery code, or ``None`` when the
    cluster is impure. The embedding is held in memory only and never written.
    """

    meeting_id: str
    split: str
    cluster_key: str
    truth: str | None
    embedding: tuple[float, ...]


def score_item(item: ClusterItem, templates: Mapping[str, Sequence[float]]) -> dict[str, float]:
    return {code: cosine(item.embedding, template) for code, template in templates.items()}


# --------------------------------------------------------------------------
# Metrics
# --------------------------------------------------------------------------


def wilson_interval(successes: int, total: int, z: float = 1.959964) -> tuple[float, float] | None:
    if total <= 0:
        return None
    p = successes / total
    denominator = 1 + z * z / total
    centre = (p + z * z / (2 * total)) / denominator
    half = z * math.sqrt(p * (1 - p) / total + z * z / (4 * total * total)) / denominator
    return (max(0.0, centre - half), min(1.0, centre + half))


def _rate(numerator: int, denominator: int) -> float | None:
    return numerator / denominator if denominator else None


def measure(
    items: Sequence[ClusterItem], templates: Mapping[str, Sequence[float]], policy: Policy
) -> dict:
    """Count identity outcomes over every cluster.

    A name suggested for an impure (mixed) cluster counts as a wrong name:
    some of its speech belongs to someone else.
    """
    gallery = set(templates)
    suggested = wrong = oog_total = oog_accepted = known_total = known_missed = 0
    impure = impure_suggested = 0
    for item in items:
        choice = decide(score_item(item, templates), policy)
        if choice is not None:
            suggested += 1
            if choice != item.truth:
                wrong += 1
        if item.truth is None:
            impure += 1
            if choice is not None:
                impure_suggested += 1
            continue
        if item.truth in gallery:
            known_total += 1
            if choice is None:
                known_missed += 1
        else:
            oog_total += 1
            if choice is not None:
                oog_accepted += 1
    interval = wilson_interval(wrong, suggested)
    return {
        "clusters": len(items),
        "impureClusters": impure,
        "impureSuggested": impure_suggested,
        "suggested": suggested,
        "wrongName": wrong,
        "wrongNameRate": _rate(wrong, suggested),
        "wrongNameRateCi95": list(interval) if interval else None,
        "outOfGalleryClusters": oog_total,
        "outOfGalleryAccepted": oog_accepted,
        "knownClusters": known_total,
        "knownMissed": known_missed,
        "missedKnownRate": _rate(known_missed, known_total),
        "coverage": _rate(suggested, len(items)),
    }


def default_grid() -> list[Policy]:
    thresholds = [round(0.20 + 0.025 * i, 3) for i in range(29)]  # 0.200 .. 0.900
    margins = [0.0, 0.025, 0.05, 0.075, 0.10, 0.15]
    return [Policy(t, m) for t in thresholds for m in margins]


def _require_split(items: Sequence[ClusterItem], split: str) -> None:
    wrong = sorted({i.split for i in items if i.split != split})
    if wrong:
        raise QualificationError(f"{split} stage received items from split(s) {wrong}")
    if not items:
        raise QualificationError(f"{split} stage received no clusters")


def calibrate(
    items: Sequence[ClusterItem],
    templates: Mapping[str, Sequence[float]],
    grid: Sequence[Policy] | None = None,
    target: float = WRONG_NAME_GATE,
) -> tuple[Policy, dict, bool]:
    """Pick the policy with the best coverage whose wrong-name rate meets ``target``.

    Ties prefer the stricter policy. When no grid point meets the target
    with at least one suggestion, the strictest policy is returned and the
    third value is ``False``.
    """
    _require_split(items, "calibration")
    grid = list(grid or default_grid())
    best: tuple[Policy, dict] | None = None
    for policy in grid:
        metrics = measure(items, templates, policy)
        if not metrics["suggested"] or metrics["wrongNameRate"] > target:
            continue
        key = (metrics["coverage"], policy.threshold, policy.margin)
        if best is None or key > (best[1]["coverage"], best[0].threshold, best[0].margin):
            best = (policy, metrics)
    if best is None:
        strictest = max(grid, key=lambda p: (p.threshold, p.margin))
        return strictest, measure(items, templates, strictest), False
    return best[0], best[1], True


# --------------------------------------------------------------------------
# Calibration artifact (frozen before the test split is touched)
# --------------------------------------------------------------------------


def canonical_hash(payload: Mapping) -> str:
    body = json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(body.encode("utf-8")).hexdigest()


def make_artifact(
    *,
    candidate: str,
    revision: str,
    preprocessing_id: str,
    dimension: int,
    corpus_id: str,
    policy: Policy,
    calibration_metrics: Mapping,
    feasible: bool,
    gallery: Sequence[str],
    inputs: Mapping[str, str],
) -> dict:
    """Freeze the calibration result.

    ``inputs`` binds the SHA-256 of the manifest and of the enrollment audio
    (``manifestSha256``, ``enrollmentSha256``) so the test stage cannot run
    on a different corpus or gallery. The hash is plain SHA-256: it catches
    edits and mix-ups, not someone who recomputes it on purpose. The owner
    records ``artifactSha256`` in the verification report before the test run.
    """
    if candidate not in CANDIDATES:
        raise QualificationError(f"unknown candidate {candidate}")
    if not FULL_REVISION.match(revision):
        raise QualificationError("model revision must be a full 40-character commit hash")
    if set(inputs) != {"manifestSha256", "enrollmentSha256"} or not all(
        isinstance(v, str) and _SHA256.match(v) for v in inputs.values()
    ):
        raise QualificationError("inputs must hold manifestSha256 and enrollmentSha256")
    body = {
        "version": ARTIFACT_VERSION,
        "candidate": candidate,
        "model": {"repository": CANDIDATES[candidate], "revision": revision},
        "preprocessingId": preprocessing_id,
        "dimension": dimension,
        "corpusId": corpus_id,
        "gallery": sorted(gallery),
        "inputs": dict(inputs),
        "policy": {"threshold": policy.threshold, "margin": policy.margin},
        "feasible": feasible,
        "calibration": dict(calibration_metrics),
    }
    return {**body, "artifactSha256": canonical_hash(body)}


def load_artifact(artifact: Mapping) -> tuple[dict, Policy]:
    body = {k: v for k, v in artifact.items() if k != "artifactSha256"}
    if artifact.get("artifactSha256") != canonical_hash(body):
        raise QualificationError("calibration artifact hash does not match; it was edited after calibration")
    if body.get("version") != ARTIFACT_VERSION:
        raise QualificationError("unsupported calibration artifact version")
    policy = Policy(float(body["policy"]["threshold"]), float(body["policy"]["margin"]))
    return body, policy


def evaluate_test(
    items: Sequence[ClusterItem],
    templates: Mapping[str, Sequence[float]],
    artifact: Mapping,
    *,
    candidate: str,
    revision: str,
    preprocessing_id: str,
    corpus_id: str,
    inputs: Mapping[str, str],
) -> dict:
    """Apply a frozen artifact to the test split and return the gate result."""
    _require_split(items, "test")
    body, policy = load_artifact(artifact)
    if body.get("inputs") != dict(inputs):
        raise QualificationError("manifest or enrollment audio changed since calibration")
    expected = (body["candidate"], body["model"]["revision"], body["preprocessingId"], body["corpusId"])
    if expected != (candidate, revision, preprocessing_id, corpus_id):
        raise QualificationError(
            "test run must use the same candidate, revision, preprocessing and corpus as calibration"
        )
    if sorted(templates) != body["gallery"]:
        raise QualificationError("test gallery differs from the calibrated gallery")
    if templates and len(next(iter(templates.values()))) != body["dimension"]:
        raise QualificationError("test embedding dimension differs from calibration")
    metrics = measure(items, templates, policy)
    return {
        "artifactSha256": artifact["artifactSha256"],
        "policy": {"threshold": policy.threshold, "margin": policy.margin},
        "metrics": metrics,
        "gate": gate(metrics, feasible=bool(body["feasible"])),
    }


def gate(metrics: Mapping, *, feasible: bool) -> dict:
    """Candidate gate from protocol §5. A pilot pass is not general accuracy.

    ``status`` is ``fail`` when the point estimate breaks the gate,
    ``inconclusive`` when there are too few suggestions to mean anything,
    and ``pass`` otherwise. The owner reads the CI upper bound alongside it.
    """
    reasons = []
    status = "pass"
    if not feasible:
        reasons.append("calibration found no policy that met the wrong-name target")
        status = "fail"
    if not metrics["suggested"]:
        reasons.append("no names were suggested; returning unknown for everything cannot pass")
        status = "fail"
    elif metrics["wrongNameRate"] > WRONG_NAME_GATE:
        reasons.append(f"wrong-name rate {metrics['wrongNameRate']:.4f} is above {WRONG_NAME_GATE}")
        status = "fail"
    elif metrics["suggested"] < MIN_SUGGESTIONS and status == "pass":
        reasons.append(f"only {metrics['suggested']} suggestions; need {MIN_SUGGESTIONS} for a usable estimate")
        status = "inconclusive"
    ci = metrics.get("wrongNameRateCi95")
    return {
        "status": status,
        "passed": status == "pass",
        "reasons": reasons,
        "wrongNameCiUpper": ci[1] if ci else None,
        "ciUpperWithinGate": bool(ci) and ci[1] <= WRONG_NAME_GATE,
        "outOfGalleryTargetMet": metrics["outOfGalleryAccepted"] == 0,
        "note": "pilot on a 3-5 person consented corpus; confidence intervals are wide",
    }
