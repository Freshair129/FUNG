"""Run one P2 voice identity qualification stage for one candidate model.

Usage (owner machine, outside the installer runtime):

  python scripts/qualify_voice_identity.py --stage calibrate --candidate C1 \
      --model-revision <40-hex> --manifest <corpus>/manifest.json \
      --corpus-root <corpus> --diarization-dir <dir> \
      --artifact <out>/C1-calibration.json --out <out>/C1-calibration-report.json

  python scripts/qualify_voice_identity.py --stage test ... \
      --artifact <out>/C1-calibration.json --out <out>/C1-test-report.json

The model must already be in the local Hugging Face cache at the pinned
revision; this script never downloads. ``--diarization-dir`` holds
``<item-id>.json`` files printed by ``scripts/diarize.py`` for every
calibration and test meeting. Embeddings and templates stay in memory and are
never written; outputs hold speaker codes, counts and timings only.

Protocol: docs/ai-system/2026-12-01-voice-identity-qualification-protocol.md
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.metadata
import json
import os
import pathlib
import platform
import sys
import tempfile
import time
import wave

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["TRANSFORMERS_OFFLINE"] = "1"
os.environ["PYANNOTE_METRICS_ENABLED"] = "0"

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import voice_identity_qualification as Q  # noqa: E402

SAMPLE_RATE = 16_000
# Enrollment: whole single-speaker clip, first 30 s. Meetings: diarization
# spans where one cluster speaks alone for >= 1 s, first 30 s in total.
PREPROCESSING_ID = "pcm16k-mono-s16le.enroll-whole-max30s.meeting-nonoverlap-1s-max30s.v2"
ENROLLMENT_SECONDS = (10.0, 30.0)
MAX_CLUSTER_MS = 30_000


def sha256_file(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def input_hashes(manifest_path: pathlib.Path, manifest: dict, root: pathlib.Path) -> dict:
    """SHA-256 of the manifest file and of every enrollment clip, in id order."""
    lines = sorted(
        f"{entry['id']}:{sha256_file(root / entry['audio'])}"
        for entry in manifest["items"]
        if entry["split"] == "enrollment"
    )
    return {
        "manifestSha256": sha256_file(manifest_path),
        "enrollmentSha256": hashlib.sha256("\n".join(lines).encode("utf-8")).hexdigest(),
    }


def read_pcm(path: pathlib.Path) -> bytes:
    with wave.open(str(path), "rb") as source:
        if (source.getframerate(), source.getnchannels(), source.getsampwidth()) != (SAMPLE_RATE, 1, 2):
            raise Q.QualificationError(
                f"{path.name} must be 16 kHz mono 16-bit WAV; convert it first "
                "(ffmpeg -i in -ac 1 -ar 16000 -sample_fmt s16 out.wav)"
            )
        return source.readframes(source.getnframes())


def pcm_slice(pcm: bytes, start_ms: int, end_ms: int) -> bytes:
    start = start_ms * SAMPLE_RATE // 1000 * 2
    end = end_ms * SAMPLE_RATE // 1000 * 2
    return pcm[start:end]


class Embedder:
    """Loads one candidate from the local cache and embeds raw PCM."""

    def __init__(self, candidate: str, revision: str):
        import numpy as np
        import torch
        from huggingface_hub import snapshot_download

        self.np, self.torch = np, torch
        self.repository = Q.CANDIDATES[candidate]
        snapshot = pathlib.Path(
            snapshot_download(self.repository, revision=revision, local_files_only=True)
        )
        self.disk_bytes = sum(p.stat().st_size for p in snapshot.rglob("*") if p.is_file())
        self.device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
        if candidate == "C1":
            from pyannote.audio import Inference, Model

            # Load the checkpoint file from the pinned snapshot so the revision
            # is the one on disk, whatever from_pretrained's hub syntax is.
            checkpoint = snapshot / "pytorch_model.bin"
            if not checkpoint.is_file():
                raise Q.QualificationError(f"{checkpoint.name} not found in the pinned snapshot")
            model = Model.from_pretrained(str(checkpoint))
            self.inference = Inference(model, window="whole", device=self.device)
            self.kind = "pyannote"
        else:
            from speechbrain.inference.speaker import EncoderClassifier

            # speechbrain copies files into savedir; keep that out of the HF cache.
            self._savedir = tempfile.TemporaryDirectory(prefix="fung-ecapa-")
            self.inference = EncoderClassifier.from_hparams(
                source=str(snapshot), savedir=self._savedir.name, run_opts={"device": str(self.device)}
            )
            self.kind = "speechbrain"
        self.seconds_embedded = 0.0
        self.seconds_audio = 0.0

    def embed(self, pcm: bytes) -> tuple[float, ...]:
        samples = self.np.frombuffer(pcm, dtype="<i2").astype("float32") / 32768.0
        waveform = self.torch.from_numpy(samples).unsqueeze(0)
        started = time.perf_counter()
        with self.torch.inference_mode():
            if self.kind == "pyannote":
                vector = self.inference({"waveform": waveform, "sample_rate": SAMPLE_RATE})
            else:
                vector = self.inference.encode_batch(waveform.to(self.device)).squeeze().cpu().numpy()
        self.seconds_embedded += time.perf_counter() - started
        self.seconds_audio += len(samples) / SAMPLE_RATE
        return tuple(float(v) for v in self.np.asarray(vector).reshape(-1))


def build_templates(manifest: dict, root: pathlib.Path, embedder: Embedder, warnings: list[str]) -> dict:
    clips: dict[str, list[tuple[float, ...]]] = {}
    for entry in manifest["items"]:
        if entry["split"] != "enrollment":
            continue
        pcm = read_pcm(root / entry["audio"])
        seconds = len(pcm) / 2 / SAMPLE_RATE
        if not ENROLLMENT_SECONDS[0] <= seconds <= ENROLLMENT_SECONDS[1]:
            warnings.append(f"{entry['id']} is {seconds:.1f}s; protocol asks for 10-30s")
        clips.setdefault(entry["speaker"], []).append(embedder.embed(pcm_slice(pcm, 0, MAX_CLUSTER_MS)))
    return {code: Q.build_template(vectors) for code, vectors in sorted(clips.items())}


def cluster_items(
    manifest: dict, root: pathlib.Path, diarization_dir: pathlib.Path, split: str,
    embedder: Embedder, counts: dict,
) -> list[Q.ClusterItem]:
    codes = [s["code"] for s in manifest["speakers"]]
    items: list[Q.ClusterItem] = []
    for entry in manifest["items"]:
        if entry["split"] != split:
            continue
        diarization_path = diarization_dir / f"{entry['id']}.json"
        if not diarization_path.is_file():
            raise Q.QualificationError(f"missing diarization output {diarization_path.name}")
        turns = Q.turns_from_diarization(json.loads(diarization_path.read_text(encoding="utf-8")))
        reference = Q.parse_rttm((root / entry["reference"]).read_text(encoding="utf-8"), codes)
        pcm = read_pcm(root / entry["audio"])
        for key in sorted({t.key for t in turns}):
            spans, total = [], 0
            for start, end in Q.non_overlap_spans(turns, key):
                end = min(end, start + MAX_CLUSTER_MS - total)
                spans.append((start, end))
                total += end - start
                if total >= MAX_CLUSTER_MS:
                    break
            if not spans:
                counts["noCleanSpeech"] += 1
                continue
            audio = b"".join(pcm_slice(pcm, s, e) for s, e in spans)
            items.append(Q.ClusterItem(
                entry["id"], split, key, Q.cluster_truth(spans, reference), embedder.embed(audio)
            ))
    return items


def machine_snapshot(embedder: Embedder) -> dict:
    versions = {}
    for package in ("torch", "numpy", "huggingface_hub", "pyannote.audio", "speechbrain"):
        try:
            versions[package] = importlib.metadata.version(package)
        except importlib.metadata.PackageNotFoundError:
            versions[package] = None
    torch = embedder.torch
    snapshot = {
        "os": platform.platform(),
        "processor": platform.processor(),
        "python": platform.python_version(),
        "packages": versions,
        "device": str(embedder.device),
        "gpu": torch.cuda.get_device_name(0) if torch.cuda.is_available() else None,
    }
    try:
        import psutil

        snapshot["ramBytes"] = psutil.virtual_memory().total
    except ImportError:
        snapshot["ramBytes"] = None
    return snapshot


def resources(embedder: Embedder) -> dict:
    torch = embedder.torch
    result = {
        "modelDiskBytes": embedder.disk_bytes,
        "embedSeconds": round(embedder.seconds_embedded, 3),
        "audioSeconds": round(embedder.seconds_audio, 3),
        "realTimeFactor": (
            round(embedder.seconds_embedded / embedder.seconds_audio, 4) if embedder.seconds_audio else None
        ),
        "peakVramBytes": torch.cuda.max_memory_allocated() if torch.cuda.is_available() else None,
    }
    try:
        import psutil

        info = psutil.Process().memory_info()
        result["peakRssBytes"] = getattr(info, "peak_wset", None) or info.rss
    except ImportError:
        result["peakRssBytes"] = None
    return result


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--stage", choices=("calibrate", "test"), required=True)
    parser.add_argument("--candidate", choices=sorted(Q.CANDIDATES), required=True)
    parser.add_argument("--model-revision", required=True)
    parser.add_argument("--manifest", type=pathlib.Path, required=True)
    parser.add_argument("--corpus-root", type=pathlib.Path, required=True)
    parser.add_argument("--diarization-dir", type=pathlib.Path, required=True)
    parser.add_argument("--artifact", type=pathlib.Path, required=True)
    parser.add_argument("--out", type=pathlib.Path, required=True)
    args = parser.parse_args()

    if not Q.FULL_REVISION.match(args.model_revision):
        parser.error("--model-revision must be a full 40-character commit hash")
    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    problems = Q.validate_manifest(manifest)
    if problems:
        for problem in problems:
            print(f"manifest: {problem}", file=sys.stderr)
        return 2
    if args.out.exists():
        print(f"{args.out} already exists; each stage result is written once", file=sys.stderr)
        return 2
    artifact = None
    if args.stage == "calibrate" and args.artifact.exists():
        print(f"{args.artifact} already exists; calibration is frozen once written", file=sys.stderr)
        return 2
    inputs = input_hashes(args.manifest, manifest, args.corpus_root)
    if args.stage == "test":
        artifact = json.loads(args.artifact.read_text(encoding="utf-8"))
        body, _policy = Q.load_artifact(artifact)  # fail before any audio is embedded
        if body.get("inputs") != inputs:
            print("manifest or enrollment audio changed since calibration", file=sys.stderr)
            return 2
        # The test split is measured once per artifact, whatever --out is.
        marker = args.artifact.with_name(args.artifact.name + ".test-done")
        try:
            with marker.open("x", encoding="utf-8") as handle:
                handle.write(f"{artifact['artifactSha256']} {args.out.name}\n")
        except FileExistsError:
            print(f"{marker.name} exists; the test split was already measured with this artifact", file=sys.stderr)
            return 2

    embedder = Embedder(args.candidate, args.model_revision)
    warnings: list[str] = []
    counts = {"noCleanSpeech": 0}
    templates = build_templates(manifest, args.corpus_root, embedder, warnings)
    if sorted(templates) != Q.gallery_codes(manifest):
        raise Q.QualificationError("every gallery speaker needs enrollment clips")
    split = "calibration" if args.stage == "calibrate" else "test"
    items = cluster_items(manifest, args.corpus_root, args.diarization_dir, split, embedder, counts)
    dimension = len(next(iter(templates.values())))

    report = {
        "stage": args.stage,
        "candidate": args.candidate,
        "model": {"repository": Q.CANDIDATES[args.candidate], "revision": args.model_revision},
        "preprocessingId": PREPROCESSING_ID,
        "dimension": dimension,
        "corpusId": manifest["corpusId"],
        "clustersWithoutCleanSpeech": counts["noCleanSpeech"],
        "gallerySpeakersNotEvaluated": sorted(set(templates) - {i.truth for i in items}),
        "warnings": warnings,
    }
    if args.stage == "calibrate":
        policy, metrics, feasible = Q.calibrate(items, templates)
        artifact = Q.make_artifact(
            candidate=args.candidate, revision=args.model_revision, preprocessing_id=PREPROCESSING_ID,
            dimension=dimension, corpus_id=manifest["corpusId"], policy=policy,
            calibration_metrics=metrics, feasible=feasible, gallery=list(templates), inputs=inputs,
        )
        args.artifact.parent.mkdir(parents=True, exist_ok=True)
        args.artifact.write_text(json.dumps(artifact, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        report.update({"artifactSha256": artifact["artifactSha256"], "feasible": feasible, "metrics": metrics})
    else:
        report.update(Q.evaluate_test(
            items, templates, artifact, candidate=args.candidate, revision=args.model_revision,
            preprocessing_id=PREPROCESSING_ID, corpus_id=manifest["corpusId"], inputs=inputs,
        ))
    report["resources"] = resources(embedder)
    report["machine"] = machine_snapshot(embedder)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps({"stage": args.stage, "out": args.out.name, "gate": report.get("gate")}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
