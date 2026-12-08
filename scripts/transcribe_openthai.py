"""Batch transcription worker for the OpenThai Edge engine (ONNX, CPU).

Same command line and JSON output as ``transcribe_transformers.py`` so the Rust
side can swap workers by profile:

    python transcribe_openthai.py <audio> [<audio> ...] [--manifest FILE]
        [--chunks-manifest FILE] [--model DIR] [--language th] [--profile cpu|gpu]

The engine always runs on the CPU; ``--profile gpu`` is accepted for
compatibility and ignored, so it never takes video memory from a summary model.
Progress goes to stderr as ``PROGRESS <0-100>``; the transcript is one JSON
object on stdout. Thai only: the model has no language detection.
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from openthai_edge import OpenThaiEdge, SAMPLE_RATE, decode_any_audio, pack_segment

DEFAULT_MODEL = "openthai-edge"


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")

    parser = argparse.ArgumentParser(description="Transcribe audio locally with OpenThai Edge.")
    parser.add_argument("audio_paths", nargs="*", help="Audio/video paths in one continuous timeline")
    parser.add_argument("--manifest", default=None, help="Newline-delimited audio path manifest")
    parser.add_argument(
        "--chunks-manifest",
        default=None,
        help="JSON array of recording audio chunks with path and startMs timestamps",
    )
    parser.add_argument(
        "--model",
        default=os.environ.get("FUNG_WHISPER_MODEL", DEFAULT_MODEL),
        help="Local OpenThai Edge model directory",
    )
    parser.add_argument("--language", default=None, help="Accepted for compatibility; the model is Thai only")
    parser.add_argument(
        "--profile",
        default=os.environ.get("FUNG_TRANSCRIPTION_PROFILE", "cpu"),
        choices=["cpu", "gpu"],
        help="Accepted for compatibility; this engine always runs on the CPU",
    )
    args = parser.parse_args()

    if args.manifest and args.chunks_manifest:
        parser.error("--manifest and --chunks-manifest cannot be used together")
    if args.chunks_manifest:
        with open(args.chunks_manifest, "r", encoding="utf-8") as handle:
            chunk_specs = json.load(handle)
        if not isinstance(chunk_specs, list) or not chunk_specs:
            parser.error("--chunks-manifest must contain a non-empty JSON array")
        if any(
            not isinstance(item, dict)
            or not isinstance(item.get("path"), str)
            or not isinstance(item.get("startMs"), int)
            or isinstance(item.get("startMs"), bool)
            or item["startMs"] < 0
            for item in chunk_specs
        ):
            parser.error("each chunk must have a path and non-negative integer startMs")
    elif args.manifest:
        with open(args.manifest, "r", encoding="utf-8") as handle:
            chunk_specs = [{"path": line.strip()} for line in handle if line.strip()]
    else:
        chunk_specs = [{"path": path} for path in args.audio_paths]
    if not chunk_specs:
        parser.error("either --manifest (non-empty) or at least one positional audio path is required")

    missing = [item["path"] for item in chunk_specs if not os.path.isfile(item["path"])]
    if missing:
        parser.error(f"audio input not found: {missing[0]}")

    def report(pct: float) -> None:
        print(f"PROGRESS {max(0, min(100, round(pct)))}", file=sys.stderr, flush=True)

    report(1)
    engine = OpenThaiEdge(args.model)
    report(5)

    segments = []
    cumulative_ms = 0
    total = len(chunk_specs)
    for index, spec in enumerate(chunk_specs):
        audio = decode_any_audio(spec["path"])
        duration_ms = round(len(audio) * 1000 / SAMPLE_RATE)
        offset_ms = spec.get("startMs", cumulative_ms)
        for start_ms, end_ms, text in engine.transcribe_long(audio):
            segments.append(pack_segment(start_ms + offset_ms, end_ms + offset_ms, text))
        cumulative_ms = max(cumulative_ms, offset_ms + duration_ms)
        report(5 + 93 * ((index + 1) / total))

    report(100)
    print(
        json.dumps(
            {
                "language": "th",
                "languageProbability": None,
                "durationMs": cumulative_ms,
                "segments": segments,
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
