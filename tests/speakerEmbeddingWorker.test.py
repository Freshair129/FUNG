import io
import json
import os
import pathlib
import re
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import speaker_embedding as W  # noqa: E402

FIXTURES = ROOT / "tests" / "fixtures" / "voice-identity"
SECOND = W.BYTES_PER_SECOND
MODEL = {"id": "pyannote/wespeaker-voxceleb-resnet34-LM", "revision": "a" * 40, "sha256": "b" * 64}


def request(spans, *, raw_header=None, **overrides):
    header = json.loads((FIXTURES / "embedding-request.json").read_text(encoding="utf-8"))
    header["model"] = dict(MODEL)
    header["spans"] = [{"spanId": span_id, "byteLength": len(pcm)} for span_id, pcm in spans]
    header.update(overrides)
    body = io.BytesIO()
    body.write(raw_header if raw_header is not None else json.dumps(header).encode("utf-8") + b"\n")
    for _span_id, pcm in spans:
        body.write(struct.pack("<I", len(pcm)) + pcm)
    body.seek(0)
    return body


class FakeEmbedder:
    def __init__(self, dimension=4, fail_on=None, vectors=None):
        self.dimension = dimension
        self.fail_on = fail_on
        self.vectors = list(vectors or [])
        self.calls = []

    def embed(self, pcm):
        self.calls.append(len(pcm))
        if self.fail_on is not None and len(pcm) == self.fail_on:
            raise RuntimeError("boom")
        if self.vectors:
            return self.vectors.pop(0)
        return [float(len(pcm) % 7 + i) for i in range(self.dimension)]


def factory(embedder):
    return lambda _model: embedder


def five_seconds():
    return b"\x00" * SECOND * 5


class ContractTests(unittest.TestCase):
    def test_fixture_request_shape_gives_fixture_response_shape(self):
        fixture = json.loads((FIXTURES / "embedding-response.json").read_text(encoding="utf-8"))
        embedder = FakeEmbedder()
        spans = [("span-1", b"\x01\x00" * (SECOND * 62 // 20)), ("span-2", b"\x00" * int(SECOND * 3.1))]
        response = W.handle(request(spans), factory(embedder))
        self.assertEqual(set(response), set(fixture))
        self.assertEqual(response["dimension"], 4)
        first, second = response["embeddings"]
        self.assertEqual(first["spanId"], "span-1")
        self.assertEqual(len(first["vector"]), 4)
        self.assertEqual(second, {"spanId": "span-2", "speechMs": 3100, "vector": None, "error": "AUDIO_TOO_SHORT"})
        self.assertEqual(len(embedder.calls), 1, "too-short spans are never embedded")

    def test_every_error_code_is_declared_in_the_contract(self):
        contract = (ROOT / "contracts" / "voice-identity-v1.yaml").read_text(encoding="utf-8")
        for code in W.ERRORS:
            self.assertIn(code, contract)

    def test_audio_paths_and_extra_span_keys_are_refused(self):
        body = request([("span-1", five_seconds())])
        header = json.loads(body.readline())
        header["spans"][0]["audioPath"] = "C:/x.wav"
        bad = io.BytesIO(json.dumps(header).encode() + b"\n" + body.read())
        response = W.handle(bad, factory(FakeEmbedder()))
        self.assertEqual(response["error"], "EMBED_FAILED")
        self.assertEqual(response["embeddings"], [])

    def test_frame_length_must_match_header_and_stream_must_end(self):
        raw = request([("span-1", five_seconds())]).getvalue()
        header_end = raw.index(b"\n") + 1
        tampered = raw[:header_end] + struct.pack("<I", SECOND * 5 - 2) + raw[header_end + 4:]
        self.assertEqual(W.handle(io.BytesIO(tampered), factory(FakeEmbedder()))["error"], "EMBED_FAILED")
        self.assertEqual(W.handle(io.BytesIO(raw + b"\x00"), factory(FakeEmbedder()))["error"], "EMBED_FAILED")
        self.assertEqual(W.handle(io.BytesIO(raw[:-10]), factory(FakeEmbedder()))["error"], "EMBED_FAILED")

    def test_header_validation(self):
        pcm = [("span-1", five_seconds())]
        cases = {
            "version": ({"version": 2}, "EMBED_FAILED"),
            "format": ({"audioFormat": {"encoding": "pcm_s16le", "sampleRate": 48000, "channels": 1}}, "EMBED_FAILED"),
            "model": ({"model": dict(MODEL, id="someone/else")}, "MODEL_INCOMPATIBLE"),
            "mutable revision": ({"model": dict(MODEL, revision="main")}, "MODEL_INCOMPATIBLE"),
            "placeholder sha": ({"model": dict(MODEL, sha256="<pinned-in-P2>")}, "MODEL_INCOMPATIBLE"),
            "min speech below floor": ({"minSpeechMs": 0}, "EMBED_FAILED"),
        }
        for name, (override, code) in cases.items():
            with self.subTest(name):
                self.assertEqual(W.handle(request(pcm, **override), factory(FakeEmbedder()))["error"], code)
        self.assertEqual(W.handle(request([("span-1", b"\x00" * 3)]), factory(FakeEmbedder()))["error"], "EMBED_FAILED")
        dup = request([("a", five_seconds()), ("a", five_seconds())])
        self.assertEqual(W.handle(dup, factory(FakeEmbedder()))["error"], "EMBED_FAILED")

    def test_extra_model_keys_are_not_echoed(self):
        response = W.handle(request([("span-1", five_seconds())], model=dict(MODEL, note="x" * 50)), factory(FakeEmbedder()))
        self.assertEqual(response["model"], MODEL)

    def test_memory_bounds_are_enforced_before_reading_audio(self):
        endless = io.BytesIO(b"{" + b" " * (W.MAX_HEADER_BYTES + 10))
        self.assertEqual(W.handle(endless, factory(FakeEmbedder()))["error"], "EMBED_FAILED")
        too_many = json.loads(request([("a", five_seconds())]).readline())
        too_many["spans"] = [{"spanId": f"s{i}", "byteLength": 2} for i in range(W.MAX_SPANS + 1)]
        self.assertEqual(W.handle(io.BytesIO(json.dumps(too_many).encode() + b"\n"), factory(FakeEmbedder()))["error"], "EMBED_FAILED")
        too_long = json.loads(request([("a", five_seconds())]).readline())
        too_long["spans"] = [{"spanId": "a", "byteLength": W.MAX_SPAN_BYTES + 2}]
        self.assertEqual(W.handle(io.BytesIO(json.dumps(too_long).encode() + b"\n"), factory(FakeEmbedder()))["error"], "EMBED_FAILED")
        too_much = json.loads(request([("a", five_seconds())]).readline())
        too_much["spans"] = [{"spanId": f"s{i}", "byteLength": W.MAX_SPAN_BYTES} for i in range(6)]
        self.assertEqual(W.handle(io.BytesIO(json.dumps(too_much).encode() + b"\n"), factory(FakeEmbedder()))["error"], "EMBED_FAILED")

    def test_bad_vectors_fail_only_their_span_and_mixed_dimensions_fail_the_request(self):
        nan = FakeEmbedder(vectors=[[1.0, float("nan")], [1.0, 2.0]])
        response = W.handle(request([("a", five_seconds()), ("b", five_seconds())]), factory(nan))
        self.assertEqual(response["embeddings"][0]["error"], "EMBED_FAILED")
        self.assertEqual(response["embeddings"][1]["vector"], [1.0, 2.0])
        mixed = FakeEmbedder(vectors=[[1.0, 2.0], [1.0, 2.0, 3.0]])
        response = W.handle(request([("a", five_seconds()), ("b", five_seconds())]), factory(mixed))
        self.assertEqual(response["error"], "EMBED_FAILED")
        self.assertEqual(response["embeddings"], [])

    def test_one_failing_span_does_not_fail_the_others(self):
        good, bad = five_seconds(), b"\x00" * SECOND * 6
        response = W.handle(request([("good", good), ("bad", bad)]), factory(FakeEmbedder(fail_on=len(bad))))
        self.assertIsNotNone(response["embeddings"][0]["vector"])
        self.assertEqual(response["embeddings"][1]["error"], "EMBED_FAILED")

    def test_model_load_errors_become_contract_codes(self):
        def refuse(_model):
            raise W.WorkerError("MODEL_ACCESS", "pinned model revision is not in the local cache")

        response = W.handle(request([("span-1", five_seconds())]), refuse)
        self.assertEqual(response["error"], "MODEL_ACCESS")
        self.assertNotIn("vector\":[", json.dumps(response))

    def test_min_speech_can_be_lowered_to_the_floor_for_matching_spans(self):
        response = W.handle(request([("short", b"\x00" * SECOND * 2)], minSpeechMs=1000), factory(FakeEmbedder()))
        self.assertIsNotNone(response["embeddings"][0]["vector"])


class SnapshotPinTests(unittest.TestCase):
    def make_snapshot(self, root, model_id, revision):
        snapshot = pathlib.Path(root) / revision
        snapshot.mkdir()
        for name in W.LOADED_FILES[model_id]:
            (snapshot / name).write_bytes(name.encode() * 3)
        return snapshot

    def test_digest_covers_every_loaded_file_and_the_revision_directory(self):
        model_id = "speechbrain/spkrec-ecapa-voxceleb"
        with tempfile.TemporaryDirectory() as root:
            snapshot = self.make_snapshot(root, model_id, "c" * 40)
            model = {"id": model_id, "revision": "c" * 40, "sha256": W.snapshot_digest(model_id, snapshot)}
            W.verify_snapshot(model, snapshot)  # no error
            (snapshot / "hyperparams.yaml").write_bytes(b"swapped: !new:os.system")
            with self.assertRaises(W.WorkerError) as caught:
                W.verify_snapshot(model, snapshot)
            self.assertEqual(caught.exception.code, "MODEL_INCOMPATIBLE")
            with self.assertRaises(W.WorkerError) as caught:
                W.verify_snapshot(dict(model, revision="d" * 40), snapshot)
            self.assertEqual(caught.exception.code, "MODEL_INCOMPATIBLE")
            (snapshot / "hyperparams.yaml").write_bytes(b"hyperparams.yaml" * 3)
            W.verify_snapshot(model, snapshot)  # restored file verifies again
            (snapshot / "custom.py").write_text("import os")
            with self.assertRaises(W.WorkerError) as caught:
                W.verify_snapshot(model, snapshot)
            self.assertEqual(caught.exception.code, "MODEL_INCOMPATIBLE")
            (snapshot / "custom.py").unlink()
            (snapshot / "classifier.ckpt").unlink()
            with self.assertRaises(W.WorkerError) as caught:
                W.snapshot_digest(model_id, snapshot)
            self.assertEqual(caught.exception.code, "MODEL_ACCESS")


class SourceAndProcessTests(unittest.TestCase):
    def test_worker_source_has_no_network_db_or_keyring_imports(self):
        source = (ROOT / "scripts" / "speaker_embedding.py").read_text(encoding="utf-8")
        imported = set(re.findall(r"^\s*(?:import|from)\s+([A-Za-z_][\w.]*)", source, re.M))
        for module in ("urllib", "requests", "socket", "http", "keyring", "sqlite3", "tempfile", "shutil"):
            self.assertFalse(any(name.split(".")[0] == module for name in imported), module)
        # Only the hashing helper opens files, and only for reading.
        self.assertEqual(source.count(".open("), 1)
        self.assertIn('path.open("rb")', source)
        for forbidden in ("write_bytes", "write_text", "os.open(", "__import__"):
            self.assertNotIn(forbidden, source)

    def test_cli_answers_one_json_line_and_scrubs_tokens(self):
        body = request([("span-1", five_seconds())]).getvalue()
        probe = (
            "import os, runpy, sys\n"
            f"sys.argv = [{str(ROOT / 'scripts' / 'speaker_embedding.py')!r}]\n"
            "real_handle = None\n"
            "ns = runpy.run_path(sys.argv[0], run_name='worker')\n"
            "def fake_load(model):\n"
            "    print('library chatter on stdout')\n"
            "    os.write(1, b'native chatter on fd 1\\n')\n"
            "    assert 'HF_TOKEN' not in os.environ and os.environ['HF_HUB_OFFLINE'] == '1'\n"
            "    raise ns['WorkerError']('MODEL_ACCESS', 'no runtime in test')\n"
            "ns['main'].__globals__['load_model'] = fake_load\n"
            "raise SystemExit(ns['main']())\n"
        )
        env = {"PATH": "", "SYSTEMROOT": os.environ.get("SYSTEMROOT", ""), "HF_TOKEN": "hf_not_a_real_token"}
        result = subprocess.run([sys.executable, "-I", "-c", probe], input=body, capture_output=True, env=env, timeout=120)
        lines = result.stdout.decode("utf-8").splitlines()
        self.assertEqual(len(lines), 1, result.stderr.decode("utf-8", "replace")[-500:])
        self.assertTrue(result.stdout.endswith(b"}\n") and not result.stdout.endswith(b"\r\n"))
        self.assertEqual(json.loads(lines[0])["error"], "MODEL_ACCESS")
        self.assertIn("library chatter", result.stderr.decode("utf-8"), "library output must go to stderr")
        self.assertIn("native chatter", result.stderr.decode("utf-8"), "fd 1 writes must go to stderr")
        self.assertNotIn("AssertionError", result.stderr.decode("utf-8"))


if __name__ == "__main__":
    unittest.main()
