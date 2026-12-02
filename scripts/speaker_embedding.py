"""Speaker-embedding worker for FUNG voice identity (P3b).

Contract: contracts/voice-identity-v1.yaml, section ``worker``.

Transport:
- stdin carries one UTF-8 JSON header line, then, for each span in header
  order, a 4-byte little-endian length followed by that many bytes of raw
  PCM16 16 kHz mono audio;
- stdout carries exactly one JSON response line. Anything a model library
  prints goes to stderr instead.

The worker never receives a file path, never writes audio or vectors to disk,
needs no network (the pinned model must already be in the local cache) and has
no database or keyring access. Native code spawns it with a scrubbed
environment and an empty private working and temp directory; the worker also
drops token variables and forces offline mode defensively.

Model pin: ``model.revision`` is a full 40-hex commit and ``model.sha256`` is
the snapshot digest from :func:`snapshot_digest` over every file the loader
reads, so a swapped config or checkpoint is caught, not only the weights.
Threat model: the Hugging Face cache belongs to the same OS user as FUNG; a
process that can rewrite it between hashing and loading already controls that
user, so the remaining hash-then-load window is accepted.

``speechMs`` is the span length. Native code sends speech spans that it has
already cut from diarization turns, so length is speech time.

Fixtures: tests/fixtures/voice-identity/embedding-request.json and
embedding-response.json.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import pathlib
import re
import struct
import sys
from typing import BinaryIO, Callable, Protocol

PROTOCOL_VERSION = 1
SAMPLE_RATE = 16_000
BYTES_PER_SECOND = SAMPLE_RATE * 2
DEFAULT_MIN_SPEECH_MS = 4_000
MIN_SPEECH_FLOOR_MS = 1_000
MAX_HEADER_BYTES = 64 * 1024
MAX_SPAN_BYTES = 120 * BYTES_PER_SECOND  # 2 minutes per span
MAX_TOTAL_BYTES = 10 * 60 * BYTES_PER_SECOND  # 10 minutes per request
MAX_SPANS = 64
AUDIO_FORMAT = {"encoding": "pcm_s16le", "sampleRate": SAMPLE_RATE, "channels": 1}
ERRORS = ("MODEL_ACCESS", "MODEL_INCOMPATIBLE", "AUDIO_TOO_SHORT", "EMBED_FAILED")
FULL_REVISION = re.compile(r"^[0-9a-f]{40}$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")
# Every file each loader reads; all of them are covered by the snapshot digest.
LOADED_FILES = {
    "pyannote/wespeaker-voxceleb-resnet34-LM": ("pytorch_model.bin",),
    "speechbrain/spkrec-ecapa-voxceleb": (
        "hyperparams.yaml",
        "embedding_model.ckpt",
        "mean_var_norm_emb.ckpt",
        "classifier.ckpt",
        "label_encoder.txt",
    ),
}
_SCRUBBED_ENV = ("HF_TOKEN", "HUGGING_FACE_HUB_TOKEN", "HUGGINGFACE_TOKEN")


class WorkerError(Exception):
    """A request-level failure, reported as a contract error code."""

    def __init__(self, code: str, detail: str):
        super().__init__(detail)
        self.code = code
        self.detail = detail


class Embedder(Protocol):
    def embed(self, pcm: bytes) -> list[float]: ...


EmbedderFactory = Callable[[dict], Embedder]


def _read_exact(stream: BinaryIO, size: int) -> bytes:
    chunks, remaining = [], size
    while remaining:
        chunk = stream.read(remaining)
        if not chunk:
            raise WorkerError("EMBED_FAILED", "stdin ended before all span bytes arrived")
        chunks.append(chunk)
        remaining -= len(chunk)
    return b"".join(chunks)


def read_header_line(stream: BinaryIO) -> bytes:
    line = stream.readline(MAX_HEADER_BYTES + 1)
    if len(line) > MAX_HEADER_BYTES or not line.endswith(b"\n"):
        raise WorkerError("EMBED_FAILED", "header line is missing or too long")
    return line


def parse_header(line: bytes) -> dict:
    try:
        header = json.loads(line.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise WorkerError("EMBED_FAILED", "header is not JSON") from error
    if not isinstance(header, dict) or header.get("version") != PROTOCOL_VERSION:
        raise WorkerError("EMBED_FAILED", "unsupported protocol version")
    if header.get("operation") != "embed":
        raise WorkerError("EMBED_FAILED", "unsupported operation")
    if header.get("audioFormat") != AUDIO_FORMAT:
        raise WorkerError("EMBED_FAILED", "audio must be pcm_s16le 16 kHz mono")
    model = header.get("model")
    if not isinstance(model, dict) or model.get("id") not in LOADED_FILES:
        raise WorkerError("MODEL_INCOMPATIBLE", "unsupported model id")
    if not isinstance(model.get("revision"), str) or not FULL_REVISION.match(model["revision"]):
        raise WorkerError("MODEL_INCOMPATIBLE", "model revision must be a full 40-hex commit")
    if not isinstance(model.get("sha256"), str) or not SHA256.match(model["sha256"]):
        raise WorkerError("MODEL_INCOMPATIBLE", "model sha256 must be a snapshot digest")
    header["model"] = {key: model[key] for key in ("id", "revision", "sha256")}
    if not isinstance(header.get("preprocessingId"), str) or not header["preprocessingId"]:
        raise WorkerError("EMBED_FAILED", "preprocessingId is required")
    spans = header.get("spans")
    if not isinstance(spans, list) or not 0 < len(spans) <= MAX_SPANS:
        raise WorkerError("EMBED_FAILED", f"spans must hold 1-{MAX_SPANS} entries")
    seen, total = set(), 0
    for span in spans:
        if not isinstance(span, dict) or set(span) != {"spanId", "byteLength"}:
            # Rejects audioPath and any other key: the worker takes bytes only.
            raise WorkerError("EMBED_FAILED", "each span holds only spanId and byteLength")
        span_id, length = span["spanId"], span["byteLength"]
        if not isinstance(span_id, str) or not span_id or len(span_id) > 128 or span_id in seen:
            raise WorkerError("EMBED_FAILED", "span ids must be unique short strings")
        if not isinstance(length, int) or isinstance(length, bool) or length <= 0 or length % 2:
            raise WorkerError("EMBED_FAILED", "byteLength must be a positive even integer")
        if length > MAX_SPAN_BYTES:
            raise WorkerError("EMBED_FAILED", "span is longer than the worker accepts")
        total += length
        seen.add(span_id)
    if total > MAX_TOTAL_BYTES:
        raise WorkerError("EMBED_FAILED", "request audio is longer than the worker accepts")
    min_speech = header.get("minSpeechMs", DEFAULT_MIN_SPEECH_MS)
    if not isinstance(min_speech, int) or isinstance(min_speech, bool) or min_speech < MIN_SPEECH_FLOOR_MS:
        raise WorkerError("EMBED_FAILED", f"minSpeechMs must be an integer >= {MIN_SPEECH_FLOOR_MS}")
    header["minSpeechMs"] = min_speech
    return header


def _span_result(span_id: str, speech_ms: int, vector=None, error: str | None = None) -> dict:
    result = {"spanId": span_id, "speechMs": speech_ms, "vector": vector}
    if error:
        result["error"] = error
    return result


def handle(stream: BinaryIO, factory: EmbedderFactory) -> dict:
    """Run one request and return the response object (never raises).

    Spans are read, embedded and released one at a time, so memory stays
    bounded by one span (at most two minutes of audio).
    """
    header = None
    try:
        header = parse_header(read_header_line(stream))
        embedder = factory(header["model"])
        embeddings, dimension = [], None
        for span in header["spans"]:
            (length,) = struct.unpack("<I", _read_exact(stream, 4))
            if length != span["byteLength"]:
                raise WorkerError("EMBED_FAILED", "frame length does not match the header")
            pcm = _read_exact(stream, length)
            speech_ms = length * 1000 // BYTES_PER_SECOND
            if speech_ms < header["minSpeechMs"]:
                embeddings.append(_span_result(span["spanId"], speech_ms, error="AUDIO_TOO_SHORT"))
                continue
            try:
                vector = [float(v) for v in embedder.embed(pcm)]
            except Exception:  # noqa: BLE001 - one bad span must not fail the others
                vector = []
            finally:
                del pcm
            if not vector or not all(math.isfinite(v) for v in vector):
                embeddings.append(_span_result(span["spanId"], speech_ms, error="EMBED_FAILED"))
                continue
            if dimension is None:
                dimension = len(vector)
            elif len(vector) != dimension:
                raise WorkerError("EMBED_FAILED", "model returned mixed dimensions")
            embeddings.append(_span_result(span["spanId"], speech_ms, vector))
        if stream.read(1):
            raise WorkerError("EMBED_FAILED", "unexpected bytes after the last span")
        return {
            "version": PROTOCOL_VERSION,
            "model": header["model"],
            "preprocessingId": header["preprocessingId"],
            # null when no span produced a vector (for example all too short)
            "dimension": dimension,
            "embeddings": embeddings,
        }
    except WorkerError as error:
        return _error_response(header, error.code, error.detail)
    except Exception:  # noqa: BLE001 - the response must stay one JSON line
        return _error_response(header, "EMBED_FAILED", "unexpected worker failure")


def _error_response(header: dict | None, code: str, detail: str) -> dict:
    # Fixed messages only: never audio, vectors, paths or caller-supplied text.
    model = header.get("model") if isinstance(header, dict) else None
    if isinstance(model, dict):
        model = {key: model.get(key) for key in ("id", "revision", "sha256")}
    else:
        model = None
    return {"version": PROTOCOL_VERSION, "model": model, "error": code, "detail": detail, "embeddings": []}


# --------------------------------------------------------------------------
# Model pin and loading
# --------------------------------------------------------------------------


def _sha256_file(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def snapshot_digest(model_id: str, snapshot: pathlib.Path) -> str:
    """SHA-256 over ``name<TAB>sha256<LF>`` for every file the loader reads.

    Raises MODEL_ACCESS when a file is missing or is not a regular file.
    """
    lines = []
    for name in sorted(LOADED_FILES[model_id]):
        path = snapshot / name
        if not path.is_file():
            raise WorkerError("MODEL_ACCESS", "pinned model snapshot is incomplete")
        lines.append(f"{name}\t{_sha256_file(path)}\n")
    return hashlib.sha256("".join(lines).encode("utf-8")).hexdigest()


def verify_snapshot(model: dict, snapshot: pathlib.Path) -> None:
    # speechbrain imports custom.py from the source when it exists; a pinned
    # ECAPA snapshot has none, so its presence means the snapshot was altered.
    if (snapshot / "custom.py").exists():
        raise WorkerError("MODEL_INCOMPATIBLE", "snapshot carries unexpected code")
    if snapshot.name != model["revision"]:
        raise WorkerError("MODEL_INCOMPATIBLE", "cached snapshot is not the pinned revision")
    if snapshot_digest(model["id"], snapshot) != model["sha256"]:
        raise WorkerError("MODEL_INCOMPATIBLE", "model files do not match the pinned digest")


def load_model(model: dict) -> Embedder:
    """Load the pinned model from the local Hugging Face cache, offline."""
    try:
        import numpy as np
        import torch
        from huggingface_hub import snapshot_download

        if model["id"].startswith("pyannote/"):
            from pyannote.audio import Inference, Model
        else:
            from speechbrain.inference.speaker import EncoderClassifier
    except ImportError as error:
        raise WorkerError("MODEL_ACCESS", "model runtime is not installed") from error
    try:
        snapshot = pathlib.Path(
            snapshot_download(model["id"], revision=model["revision"], local_files_only=True)
        )
    except Exception as error:  # noqa: BLE001
        raise WorkerError("MODEL_ACCESS", "pinned model revision is not in the local cache") from error
    verify_snapshot(model, snapshot)

    try:
        if model["id"].startswith("pyannote/"):
            inference = Inference(Model.from_pretrained(str(snapshot / "pytorch_model.bin")), window="whole")

            def run(waveform):
                return inference({"waveform": waveform, "sample_rate": SAMPLE_RATE})
        else:
            # speechbrain links or copies model files into savedir and reuses
            # any file already there, so savedir must be new and empty: mkdir
            # without exist_ok fails on a stale or planted directory. It lives
            # under the worker's private working directory, never the shared
            # cache, and holds public model files only, no audio or vectors.
            savedir = pathlib.Path.cwd() / f"speechbrain-model-{os.getpid()}-{os.urandom(4).hex()}"
            savedir.mkdir()
            options = {}
            try:
                from speechbrain.utils.fetching import LocalStrategy

                # Copy instead of symlink: symlinks need extra rights on Windows.
                options["local_strategy"] = LocalStrategy.COPY
            except ImportError:
                pass
            classifier = EncoderClassifier.from_hparams(source=str(snapshot), savedir=str(savedir), **options)

            def run(waveform):
                return classifier.encode_batch(waveform).squeeze().cpu().numpy()
    except WorkerError:
        raise
    except Exception as error:  # noqa: BLE001 - a broken model is not an audio error
        raise WorkerError("MODEL_INCOMPATIBLE", "pinned model failed to load") from error

    class _ModelEmbedder:
        def embed(self, pcm: bytes) -> list[float]:
            samples = np.frombuffer(pcm, dtype="<i2").astype("float32") / 32768.0
            with torch.inference_mode():
                vector = run(torch.from_numpy(samples).unsqueeze(0))
            return [float(v) for v in np.asarray(vector).reshape(-1)]

    return _ModelEmbedder()


def _isolate_environment() -> None:
    for name in _SCRUBBED_ENV:
        os.environ.pop(name, None)
    os.environ.update(
        {
            "HF_HUB_OFFLINE": "1",
            "TRANSFORMERS_OFFLINE": "1",
            "HF_HUB_DISABLE_TELEMETRY": "1",
            "PYANNOTE_METRICS_ENABLED": "0",
            "PYTHONDONTWRITEBYTECODE": "1",
        }
    )
    sys.dont_write_bytecode = True


def main() -> int:
    _isolate_environment()
    # Keep the real stdout for the single response line and send anything a
    # library prints to stderr, so the contract's one JSON line holds.
    # newline="\n" keeps the response a single LF-terminated line on Windows.
    response_out = os.fdopen(os.dup(sys.stdout.fileno()), "w", encoding="utf-8", newline="\n")
    sys.stdout.flush()
    os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
    sys.stdout = sys.stderr
    response = handle(sys.stdin.buffer, load_model)
    response_out.write(json.dumps(response, separators=(",", ":")) + "\n")
    response_out.flush()
    return 0 if "error" not in response else 1


if __name__ == "__main__":
    raise SystemExit(main())
