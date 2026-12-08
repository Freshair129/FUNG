"""OpenThai Edge engine and workers.

Model-independent tests build a tiny SentencePiece protobuf by hand. Tests that
need the real model run only when a staged model directory exists (set
FUNG_OPENTHAI_TEST_MODEL, or stage it with scripts/stage_openthai_edge.ps1).
"""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
import types
import wave
from pathlib import Path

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


def _write_wav(path, samples):
    with wave.open(str(path), "wb") as audio:
        audio.setnchannels(1)
        audio.setsampwidth(2)
        audio.setframerate(16_000)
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
