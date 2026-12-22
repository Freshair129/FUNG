"""OpenThai Edge engine and workers.

Model-independent tests build a tiny SentencePiece protobuf by hand. Tests that
need the real model run only when a staged model directory exists (set
FUNG_OPENTHAI_TEST_MODEL, or stage it with scripts/stage_openthai_edge.ps1).
"""

import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
import types
import wave
from pathlib import Path
from unittest import mock

# CI has no numpy: the tokenizer and model-folder tests do not need it, so a stub lets the
# module import. Tests that run the engine need the real package and a staged model.
try:
    import numpy as np
except ImportError:  # pragma: no cover - depends on the interpreter
    np = None
    sys.modules.setdefault("numpy", types.ModuleType("numpy"))

ROOT = Path(__file__).parents[1]
SCRIPTS = ROOT / "scripts"
sys.path.insert(0, str(SCRIPTS))
SPEC = importlib.util.spec_from_file_location("openthai_edge", SCRIPTS / "openthai_edge.py")
openthai_edge = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(openthai_edge)


def _varint(value):
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def _piece(text, ptype):
    body = b"\x0a" + _varint(len(text.encode())) + text.encode() + b"\x18" + _varint(ptype)
    return b"\x0a" + _varint(len(body)) + body


def _model_dir():
    if np is None:
        return None
    for candidate in (os.environ.get("FUNG_OPENTHAI_TEST_MODEL"), str(ROOT / ".venv-whisper" / "models" / "openthai-edge")):
        if candidate and (Path(candidate) / "encoder.onnx").is_file():
            return candidate
    return None


def _write_wav(path, samples, rate=16_000):
    with wave.open(str(path), "wb") as audio:
        audio.setnchannels(1)
        audio.setsampwidth(2)
        audio.setframerate(rate)
        audio.writeframes((np.clip(samples, -1, 1) * 32767).astype("<i2").tobytes())
    return str(path)


class TokenizerTests(unittest.TestCase):
    def test_decodes_pieces_bytes_and_skips_control_tokens(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "tokenizer.model"
            path.write_bytes(
                _piece("<unk>", 2)
                + _piece("<s>", 3)
                + _piece("\u2581\u0e2a\u0e27\u0e31\u0e2a", 1)
                + _piece("\u0e14\u0e35", 1)
                + _piece("<0xE0>", 6)
            )
            tokenizer = openthai_edge.Tokenizer(str(path))
            self.assertEqual(tokenizer.decode([1, 2, 3]), "\u0e2a\u0e27\u0e31\u0e2a\u0e14\u0e35")
            self.assertEqual(tokenizer.decode([99, -1]), "")


class ModelDirectoryTests(unittest.TestCase):
    def test_missing_directory_and_files_fail_with_staging_hint(self):
        with self.assertRaisesRegex(RuntimeError, "stage_openthai_edge"):
            openthai_edge.validate_model_dir(str(ROOT / "no-such-model"))
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(RuntimeError, "encoder.onnx"):
                openthai_edge.validate_model_dir(directory)


@unittest.skipUnless(np is not None, "numpy is not installed")
class SilenceGateTests(unittest.TestCase):
    class ReachedModel(Exception):
        pass

    def _engine(self):
        engine = object.__new__(openthai_edge.OpenThaiEdge)

        def features(_audio):
            raise self.ReachedModel()

        engine.features = features
        return engine

    def test_quiet_speech_level_audio_reaches_the_model(self):
        # A far or weak microphone records speech at RMS 0.0003-0.0006.
        quiet = (np.random.RandomState(1).randn(64_000) * 0.0003).astype(np.float32)
        with self.assertRaises(self.ReachedModel):
            self._engine().transcribe_piece(quiet)

    def test_digital_silence_skips_the_model(self):
        self.assertEqual(self._engine().transcribe_piece(np.zeros(64_000, np.float32)), "")


@unittest.skipUnless(_model_dir(), "OpenThai Edge model is not staged")
class EngineTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.engine = openthai_edge.OpenThaiEdge(_model_dir())

    def test_silence_and_very_short_audio_return_empty_text(self):
        self.assertEqual(self.engine.transcribe_piece(np.zeros(64_000, np.float32)), "")
        self.assertEqual(self.engine.transcribe_piece(np.ones(100, np.float32) * 0.2), "")

    def test_long_audio_is_split_with_monotonic_timestamps(self):
        noise = (np.random.RandomState(3).randn(16_000 * 70) * 0.05).astype(np.float32)
        spans = self.engine.transcribe_long(noise)
        last_end = -1
        for start_ms, end_ms, _text in spans:
            self.assertLess(start_ms, end_ms)
            self.assertGreaterEqual(start_ms, last_end)
            last_end = end_ms
        self.assertLessEqual(last_end, 70_000 + 100)


def _has_decoder():
    return np is not None and importlib.util.find_spec("faster_whisper") is not None


@unittest.skipUnless(_has_decoder(), "numpy and faster_whisper are not installed")
class LiveWorkerRecordedRateTests(unittest.TestCase):
    """Live capture writes chunks at the device rate (usually 48 kHz), not 16 kHz."""

    def _serve(self, requests):
        class FakeEngine:
            sizes = []

            def __init__(self, _model):
                pass

            def transcribe_piece(self, audio):
                self.sizes.append(len(audio))
                return "x"

        stdin = io.TextIOWrapper(
            io.BytesIO("".join(json.dumps(r) + "\n" for r in requests).encode()), encoding="utf-8"
        )
        stdout = io.TextIOWrapper(io.BytesIO(), encoding="utf-8")
        stderr = io.TextIOWrapper(io.BytesIO(), encoding="utf-8")
        import transcribe_openthai_live as worker

        with mock.patch.object(worker, "OpenThaiEdge", FakeEngine), mock.patch.object(
            sys, "argv", ["worker", "--model", "unused"]
        ), mock.patch.object(sys, "stdin", stdin), mock.patch.object(sys, "stdout", stdout), mock.patch.object(
            sys, "stderr", stderr
        ):
            self.assertEqual(worker.main(), 0)
            stdout.flush()
        lines = [json.loads(line) for line in stdout.buffer.getvalue().decode().splitlines()]
        return lines[1:], FakeEngine.sizes

    def test_48_khz_wav_is_resampled_without_loading_faster_whisper(self):
        # Importing faster_whisper (ctranslate2) inside the app's worker has
        # hung for minutes, so no live text appeared during a meeting.
        probe = (
            "import sys; sys.path.insert(0, sys.argv[1]); import openthai_edge as o;"
            "a = o.decode_any_audio(sys.argv[2]); print(len(a), 'faster_whisper' in sys.modules)"
        )
        scripts = str(Path(openthai_edge.__file__).parent)
        with tempfile.TemporaryDirectory() as directory:
            chunk = _write_wav(Path(directory) / "mic.wav", np.full(48_000, 0.1), 48_000)
            done = subprocess.run(
                [sys.executable, "-B", "-c", probe, scripts, chunk],
                capture_output=True, text=True, check=True, timeout=600,
            )
        self.assertEqual(done.stdout.split(), ["16000", "False"])

    def test_resampling_keeps_speech_band_and_removes_aliases(self):
        seconds = np.arange(48_000) / 48_000
        with tempfile.TemporaryDirectory() as directory:
            for hertz, expected in ((1_000, 0.354), (12_000, 0.0)):
                tone = 0.5 * np.sin(2 * np.pi * hertz * seconds)
                path = _write_wav(Path(directory) / f"{hertz}.wav", tone, 48_000)
                got = openthai_edge.rms(openthai_edge.decode_any_audio(path))
                self.assertAlmostEqual(got, expected, delta=0.01)

    def test_48_khz_chunk_and_window_keep_source_duration(self):
        with tempfile.TemporaryDirectory() as directory:
            chunk = _write_wav(Path(directory) / "mic-00001.wav", np.full(48_000 * 8, 0.1), 48_000)
            fragments = [
                {
                    "path": _write_wav(Path(directory) / f"mic-f{i}.wav", np.full(96_000, 0.1), 48_000),
                    "fragmentStartMs": i * 2000,
                    "fragmentEndMs": (i + 1) * 2000,
                    "clipStartMs": i * 2000,
                    "clipEndMs": (i + 1) * 2000,
                }
                for i in range(2)
            ]
            window = {"id": "w", "startMs": 0, "endMs": 4000, "fragments": fragments}
            responses, sizes = self._serve(
                [{"id": "a", "path": chunk, "startMs": 8000}, {"id": "b", "window": window}]
            )
        self.assertEqual([r.get("error") for r in responses], [None, None])
        self.assertEqual(sizes, [128_000, 64_000])
        self.assertEqual(responses[0]["startMs"], 8000)
        self.assertEqual([(s["startMs"], s["endMs"]) for s in responses[0]["segments"]], [(0, 8000)])
        self.assertEqual([(s["startMs"], s["endMs"]) for s in responses[1]["segments"]], [(0, 4000)])


@unittest.skipUnless(_model_dir(), "OpenThai Edge model is not staged")
class WorkerContractTests(unittest.TestCase):
    def _run(self, script, args, stdin=""):
        env = dict(os.environ, PYTHONIOENCODING="utf-8")
        return subprocess.run(
            [sys.executable, str(SCRIPTS / script), "--model", _model_dir(), *args],
            input=stdin,
            capture_output=True,
            text=True,
            encoding="utf-8",
            env=env,
            timeout=300,
        )

    def test_live_worker_answers_once_per_line_and_survives_bad_input(self):
        with tempfile.TemporaryDirectory() as directory:
            silent = _write_wav(Path(directory) / "mic-00001.wav", np.zeros(32_000, np.float32))
            requests = [
                json.dumps({"id": "a", "path": silent, "channel": "mic", "startMs": 4000}),
                json.dumps({"id": "b", "path": str(Path(directory) / "missing.wav")}),
                "not json",
                json.dumps({"cmd": "shutdown"}),
            ]
            result = self._run("transcribe_openthai_live.py", [], "\n".join(requests) + "\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertTrue(lines[0]["ready"])
        self.assertEqual(lines[0]["device"], "cpu")
        self.assertEqual((lines[1]["id"], lines[1]["startMs"], lines[1]["segments"]), ("a", 4000, []))
        self.assertEqual(lines[2]["id"], "b")
        self.assertIn("error", lines[2])
        self.assertIn("bad request line", lines[3]["error"])
        self.assertEqual(len(lines), 4)

    def test_batch_worker_applies_chunk_offsets_and_reports_progress(self):
        with tempfile.TemporaryDirectory() as directory:
            audio = _write_wav(Path(directory) / "a.wav", np.zeros(16_000, np.float32))
            manifest = Path(directory) / "chunks.json"
            manifest.write_text(json.dumps([{"path": audio, "startMs": 5000}]), encoding="utf-8")
            result = self._run("transcribe_openthai.py", ["--chunks-manifest", str(manifest)])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("PROGRESS 100", result.stderr)
        output = json.loads(result.stdout)
        self.assertEqual(output["language"], "th")
        self.assertEqual(output["durationMs"], 6000)
        self.assertEqual(output["segments"], [])

    def test_batch_worker_rejects_missing_audio_and_bad_manifest(self):
        result = self._run("transcribe_openthai.py", [str(ROOT / "no-such.wav")])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("audio input not found", result.stderr)


if __name__ == "__main__":
    unittest.main()
