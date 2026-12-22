"""Persistent live-transcription worker for the OpenThai Edge engine (ONNX, CPU).

Speaks the same newline-delimited JSON contract as ``transcribe_live.py`` (one
response per request, in order; a bad chunk returns ``{"id", "error"}`` and the
process keeps running; ``{"ready": true, ...}`` once after the model loads;
``{"cmd": "shutdown"}`` ends the session), including the bounded ``window``
requests that the Rust coordinator builds from finalized fragments.

The engine runs on the CPU only, so a summary model can keep the whole GPU. On
the reference test machine a 4 s chunk takes about 0.06 s.
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from openthai_edge import OpenThaiEdge, SAMPLE_RATE, decode_any_audio, pack_segment
from transcribe_live import materialize_decode_window

DEFAULT_MODEL = "openthai-edge"


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    sys.stdin.reconfigure(encoding="utf-8")

    parser = argparse.ArgumentParser(description="Persistent chunk transcriber (OpenThai Edge).")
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

    engine = OpenThaiEdge(args.model)
    print(
        json.dumps(
            {
                "ready": True,
                "model": args.model,
                "device": "cpu",
                "computeType": "float32",
                "backend": "onnxruntime",
            },
            ensure_ascii=False,
        ),
        flush=True,
    )

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except json.JSONDecodeError as error:
            print(json.dumps({"error": f"bad request line: {error}"}, ensure_ascii=False), flush=True)
            continue

        if request.get("cmd") == "shutdown":
            break

        response = {
            "id": request.get("id"),
            "channel": request.get("channel"),
            "startMs": request.get("startMs", 0),
        }
        temporary_path = None
        try:
            window = request.get("window")
            if window is not None:
                temporary_path = materialize_decode_window(window)
                audio_path = temporary_path
                response["windowId"] = window.get("id")
                response["windowStartMs"] = window.get("startMs")
                response["windowEndMs"] = window.get("endMs")
                response["finalWindow"] = bool(window.get("final", False))
            else:
                audio_path = request.get("path")
            # Chunks and windows arrive at the capture device rate; this resamples.
            audio = decode_any_audio(audio_path)
            text = engine.transcribe_piece(audio)
            duration_ms = round(len(audio) * 1000 / SAMPLE_RATE)
            response["segments"] = [pack_segment(0, duration_ms, text)] if text else []
            response["language"] = "th"
        except Exception as error:  # noqa: BLE001 — one bad chunk must not kill the session
            response["error"] = str(error)
        finally:
            if temporary_path is not None:
                try:
                    os.unlink(temporary_path)
                except OSError as error:
                    print(f"could not remove temporary decode window: {error}", file=sys.stderr)
        print(json.dumps(response, ensure_ascii=False), flush=True)

    return 0


if __name__ == "__main__":
    sys.exit(main())
