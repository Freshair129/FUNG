import copy
import json
import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import voice_identity_qualification as Q  # noqa: E402

EXAMPLE = ROOT / "tests" / "fixtures" / "voice-identity" / "qualification-manifest.example.json"
REVISION = "a" * 40


def manifest():
    return json.loads(EXAMPLE.read_text(encoding="utf-8"))


def item(split, truth, vector, key="s:0"):
    return Q.ClusterItem("m", split, key, truth, tuple(vector))


TEMPLATES = {"spk-01": [1.0, 0.0, 0.0], "spk-02": [0.0, 1.0, 0.0]}


class ManifestTests(unittest.TestCase):
    def test_example_manifest_is_valid(self):
        self.assertEqual(Q.validate_manifest(manifest()), [])

    def test_rejects_real_names_and_unknown_keys(self):
        data = manifest()
        data["speakers"][0]["name"] = "Somchai"
        problems = Q.validate_manifest(data)
        self.assertTrue(any("no names allowed" in p for p in problems), problems)

    def test_requires_consent_that_is_not_withdrawn(self):
        data = manifest()
        data["speakers"][1]["consent"]["withdrawn"] = True
        self.assertTrue(any("withdrawn" in p for p in Q.validate_manifest(data)))
        data = manifest()
        del data["speakers"][1]["consent"]
        self.assertTrue(any("no consent record" in p for p in Q.validate_manifest(data)))

    def test_requires_an_out_of_gallery_speaker_who_is_not_enrolled(self):
        data = manifest()
        for speaker in data["speakers"]:
            speaker["inGallery"] = True
        problems = Q.validate_manifest(data)
        self.assertTrue(any("outside the gallery" in p for p in problems), problems)
        data = manifest()
        outsider = next(s["code"] for s in data["speakers"] if not s["inGallery"])
        data["items"].append({"id": "e-extra", "split": "enrollment", "speaker": outsider, "audio": "x.wav"})
        self.assertTrue(any("must not be enrolled" in p for p in Q.validate_manifest(data)))

    def test_requires_three_enrollment_clips_per_gallery_speaker(self):
        data = manifest()
        data["items"] = [i for i in data["items"] if i["id"] != "e-spk-01-3"]
        self.assertTrue(any("spk-01 needs at least 3" in p for p in Q.validate_manifest(data)))

    def test_rejects_the_same_file_in_two_items(self):
        data = manifest()
        test_item = next(i for i in data["items"] if i["split"] == "test")
        test_item["audio"] = "./Enrollment/spk-01-1.wav"
        problems = Q.validate_manifest(data)
        self.assertTrue(any("reuses a file" in p for p in problems), problems)
        data = manifest()
        meetings = [i for i in data["items"] if i["split"] != "enrollment"]
        meetings[1]["reference"] = meetings[0]["reference"]
        self.assertTrue(any("reuses a file" in p for p in Q.validate_manifest(data)))

    def test_rejects_paths_outside_corpus_root(self):
        for bad in ("../secret.wav", "C:/audio/a.wav", "/abs/a.wav"):
            data = manifest()
            data["items"][0]["audio"] = bad
            self.assertTrue(any(".audio" in p for p in Q.validate_manifest(data)), bad)

    def test_requires_all_conditions_and_both_meeting_splits(self):
        data = manifest()
        for entry in data["items"]:
            if "conditions" in entry:
                entry["conditions"] = [c for c in entry["conditions"] if c != "overlap"]
        self.assertTrue(any("overlap" in p for p in Q.validate_manifest(data)))
        data = manifest()
        data["items"] = [i for i in data["items"] if i["split"] != "test"]
        self.assertTrue(any("no test meetings" in p for p in Q.validate_manifest(data)))


class SpanTests(unittest.TestCase):
    def test_rttm_maps_unlisted_speakers_to_other(self):
        text = "SPEAKER m 1 0.0 2.5 <NA> <NA> spk-01 <NA> <NA>\nSPEAKER m 1 3 1 <NA> <NA> guest <NA> <NA>\n"
        turns = Q.parse_rttm(text, ["spk-01"])
        self.assertEqual(turns, [Q.Turn("spk-01", 0, 2500), Q.Turn("other", 3000, 4000)])
        with self.assertRaises(Q.QualificationError):
            Q.parse_rttm("SPEAKER m 1 x 1 <NA> <NA> spk-01 <NA> <NA>", ["spk-01"])

    def test_non_overlap_spans_remove_other_speakers_and_short_pieces(self):
        turns = [Q.Turn("a", 0, 5000), Q.Turn("b", 2000, 2500), Q.Turn("b", 4500, 6000), Q.Turn("a", 7000, 7500)]
        self.assertEqual(Q.non_overlap_spans(turns, "a"), [(0, 2000), (2500, 4500)])

    def test_reads_diarize_worker_output(self):
        payload = {"durationMs": 10, "turns": [{"speakerKey": "s:0", "startMs": 0, "endMs": 900}]}
        self.assertEqual(Q.turns_from_diarization(payload), [Q.Turn("s:0", 0, 900)])

    def test_cluster_truth_needs_purity(self):
        reference = [Q.Turn("spk-01", 0, 9000), Q.Turn("spk-02", 9000, 10000)]
        self.assertEqual(Q.cluster_truth([(0, 10000)], reference), "spk-01")
        mixed = [Q.Turn("spk-01", 0, 6000), Q.Turn("spk-02", 6000, 10000)]
        self.assertIsNone(Q.cluster_truth([(0, 10000)], mixed))
        self.assertEqual(Q.cluster_truth([(0, 10000)], [Q.Turn("other", 0, 10000)]), "other")
        overlapped = [Q.Turn("spk-01", 0, 10000), Q.Turn("spk-02", 0, 3000)]
        self.assertIsNone(Q.cluster_truth([(0, 10000)], overlapped))


class DecisionTests(unittest.TestCase):
    def test_template_is_normalized_mean(self):
        template = Q.build_template([[2.0, 0.0], [0.0, 3.0]])
        self.assertAlmostEqual(template[0], template[1])
        self.assertAlmostEqual(sum(v * v for v in template), 1.0)
        with self.assertRaises(Q.QualificationError):
            Q.build_template([[1.0, 0.0], [1.0]])
        with self.assertRaises(Q.QualificationError):
            Q.l2_normalize([0.0, float("nan")])

    def test_decide_requires_threshold_and_margin(self):
        policy = Q.Policy(0.5, 0.1)
        self.assertEqual(Q.decide({"spk-01": 0.8, "spk-02": 0.3}, policy), "spk-01")
        self.assertIsNone(Q.decide({"spk-01": 0.4, "spk-02": 0.1}, policy))
        self.assertIsNone(Q.decide({"spk-01": 0.8, "spk-02": 0.75}, policy))

    def test_measure_counts_wrong_names_out_of_gallery_and_impure(self):
        items = [
            item("test", "spk-01", [1, 0.1, 0]),  # right
            item("test", "spk-02", [1, 0.2, 0]),  # wrong name
            item("test", "spk-03", [0, 0, 1]),  # outsider, unknown
            item("test", "spk-03", [0.1, 1, 0]),  # outsider accepted
            item("test", None, [1, 0, 0]),  # impure but named: counts as wrong
            item("test", "other", [0, 0.9, 0.1]),  # unlisted voice accepted
        ]
        metrics = Q.measure(items, TEMPLATES, Q.Policy(0.5, 0.1))
        self.assertEqual(metrics["impureClusters"], 1)
        self.assertEqual(metrics["impureSuggested"], 1)
        self.assertEqual(metrics["suggested"], 5)
        self.assertEqual(metrics["wrongName"], 4)
        self.assertEqual(metrics["outOfGalleryClusters"], 3)
        self.assertEqual(metrics["outOfGalleryAccepted"], 2)
        self.assertEqual(metrics["knownMissed"], 0)
        self.assertAlmostEqual(metrics["coverage"], 5 / 6)
        low, high = metrics["wrongNameRateCi95"]
        self.assertLess(low, 4 / 5)
        self.assertGreater(high, 4 / 5)

    def test_wilson_interval_handles_zero_and_empty(self):
        self.assertIsNone(Q.wilson_interval(0, 0))
        low, high = Q.wilson_interval(0, 50)
        self.assertEqual(low, 0.0)
        self.assertGreater(high, 0.05)


class CalibrationAndFreezeTests(unittest.TestCase):
    def calibration_items(self):
        return [
            item("calibration", "spk-01", [1, 0.05, 0]),
            item("calibration", "spk-02", [0.05, 1, 0]),
            item("calibration", "spk-03", [0.6, 0.55, 0.6]),
        ]

    def test_calibration_picks_widest_safe_policy(self):
        policy, metrics, feasible = Q.calibrate(self.calibration_items(), TEMPLATES)
        self.assertTrue(feasible)
        self.assertEqual(metrics["wrongName"], 0)
        self.assertEqual(metrics["outOfGalleryAccepted"], 0)
        self.assertEqual(metrics["coverage"], 2 / 3)

    def test_calibration_reports_infeasible_instead_of_passing(self):
        bad = [item("calibration", "spk-02", [1, 0, 0])]
        policy, _metrics, feasible = Q.calibrate(bad, TEMPLATES)
        self.assertFalse(feasible)
        self.assertEqual(policy, max(Q.default_grid(), key=lambda p: (p.threshold, p.margin)))

    def test_stages_refuse_the_wrong_split(self):
        with self.assertRaises(Q.QualificationError):
            Q.calibrate([item("test", "spk-01", [1, 0, 0])], TEMPLATES)

    INPUTS = {"manifestSha256": "1" * 64, "enrollmentSha256": "2" * 64}

    def artifact(self):
        policy, metrics, feasible = Q.calibrate(self.calibration_items(), TEMPLATES)
        return Q.make_artifact(
            candidate="C1", revision=REVISION, preprocessing_id="p1", dimension=3,
            corpus_id="corpus", policy=policy, calibration_metrics=metrics,
            feasible=feasible, gallery=list(TEMPLATES), inputs=self.INPUTS,
        )

    def run_test(self, artifact, items=None, **overrides):
        args = dict(candidate="C1", revision=REVISION, preprocessing_id="p1", corpus_id="corpus", inputs=self.INPUTS)
        args.update(overrides)
        items = items or [item("test", "spk-01", [1, 0, 0]), item("test", "spk-03", [0, 0, 1])]
        return Q.evaluate_test(items, TEMPLATES, artifact, **args)

    def test_artifact_requires_full_revision_and_input_hashes(self):
        base = dict(
            candidate="C1", revision=REVISION, preprocessing_id="p1", dimension=3,
            corpus_id="corpus", policy=Q.Policy(0.5, 0), calibration_metrics={},
            feasible=True, gallery=["spk-01"], inputs=self.INPUTS,
        )
        for override in ({"revision": "main"}, {"inputs": {"manifestSha256": "1" * 64}}):
            with self.assertRaises(Q.QualificationError, msg=str(override)):
                Q.make_artifact(**{**base, **override})

    def test_few_suggestions_are_inconclusive_not_passed(self):
        result = self.run_test(self.artifact())
        self.assertEqual(result["gate"]["status"], "inconclusive", result)
        self.assertFalse(result["gate"]["passed"])
        self.assertTrue(result["gate"]["outOfGalleryTargetMet"])

    def test_enough_clean_suggestions_pass(self):
        items = [item("test", "spk-01", [1, 0, 0], key=f"s:{n}") for n in range(Q.MIN_SUGGESTIONS)]
        result = self.run_test(self.artifact(), items=items)
        self.assertEqual(result["gate"]["status"], "pass", result)
        self.assertFalse(result["gate"]["ciUpperWithinGate"])  # 30 is still a pilot

    def test_changed_corpus_inputs_are_refused(self):
        changed = {**self.INPUTS, "enrollmentSha256": "3" * 64}
        with self.assertRaises(Q.QualificationError):
            self.run_test(self.artifact(), inputs=changed)

    def test_edited_artifact_is_refused(self):
        artifact = self.artifact()
        edited = copy.deepcopy(artifact)
        edited["policy"]["threshold"] = 0.0
        with self.assertRaises(Q.QualificationError):
            self.run_test(edited)

    def test_test_run_must_match_calibration_setup(self):
        artifact = self.artifact()
        for override in ({"candidate": "C2"}, {"revision": "b" * 40}, {"preprocessing_id": "p2"}, {"corpus_id": "x"}):
            with self.assertRaises(Q.QualificationError, msg=str(override)):
                self.run_test(artifact, **override)

    def test_gate_fails_when_nothing_is_suggested_or_too_many_are_wrong(self):
        empty = Q.measure([item("test", "spk-03", [0, 0, 1])], TEMPLATES, Q.Policy(0.9, 0))
        self.assertFalse(Q.gate(empty, feasible=True)["passed"])
        wrong = Q.measure([item("test", "spk-02", [1, 0, 0])], TEMPLATES, Q.Policy(0.5, 0))
        self.assertFalse(Q.gate(wrong, feasible=True)["passed"])
        good = Q.measure([item("test", "spk-01", [1, 0, 0])], TEMPLATES, Q.Policy(0.5, 0))
        self.assertFalse(Q.gate(good, feasible=False)["passed"])


class RunnerGlueTests(unittest.TestCase):
    """Runner logic with a fake embedder; no model, torch or real audio."""

    @classmethod
    def setUpClass(cls):
        import qualify_voice_identity as R

        cls.R = R

    def write_wav(self, path, seconds):
        import wave

        path.parent.mkdir(parents=True, exist_ok=True)
        with wave.open(str(path), "wb") as target:
            target.setnchannels(1)
            target.setsampwidth(2)
            target.setframerate(16000)
            target.writeframes(b"\x01\x00" * int(16000 * seconds))

    def test_runner_does_not_import_model_stacks_at_load(self):
        for heavy in ("torch", "pyannote.audio", "speechbrain"):
            self.assertNotIn(heavy, sys.modules)

    def test_rejects_non_16k_mono_audio(self):
        import tempfile
        import wave

        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "stereo.wav"
            with wave.open(str(path), "wb") as target:
                target.setnchannels(2)
                target.setsampwidth(2)
                target.setframerate(16000)
                target.writeframes(b"\x00" * 64)
            with self.assertRaises(Q.QualificationError):
                self.R.read_pcm(path)

    def test_test_stage_refuses_second_run_and_changed_inputs_before_loading_a_model(self):
        import tempfile
        from unittest import mock

        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            data = manifest()
            for entry in data["items"]:
                if entry["split"] == "enrollment":
                    self.write_wav(root / entry["audio"], 1)
            manifest_path = root / "manifest.json"
            manifest_path.write_text(json.dumps(data), encoding="utf-8")
            inputs = self.R.input_hashes(manifest_path, data, root)
            artifact = Q.make_artifact(
                candidate="C1", revision=REVISION, preprocessing_id=self.R.PREPROCESSING_ID, dimension=3,
                corpus_id=data["corpusId"], policy=Q.Policy(0.5, 0), calibration_metrics={},
                feasible=True, gallery=Q.gallery_codes(data), inputs=inputs,
            )
            artifact_path = root / "out" / "C1-calibration.json"
            artifact_path.parent.mkdir()
            artifact_path.write_text(json.dumps(artifact), encoding="utf-8")
            argv = [
                "qualify", "--stage", "test", "--candidate", "C1", "--model-revision", REVISION,
                "--manifest", str(manifest_path), "--corpus-root", str(root),
                "--diarization-dir", str(root), "--artifact", str(artifact_path),
            ]

            def run(out_name):
                with mock.patch.object(sys, "argv", argv + ["--out", str(root / "out" / out_name)]), \
                        mock.patch.object(self.R, "Embedder", side_effect=AssertionError("model loaded")), \
                        mock.patch("sys.stderr"):
                    return self.R.main()

            marker = artifact_path.with_name(artifact_path.name + ".test-done")
            marker.write_text("earlier run\n", encoding="utf-8")
            self.assertEqual(run("second.json"), 2)
            marker.unlink()
            self.write_wav(root / "enrollment" / "spk-01-1.wav", 2)  # enrollment changed
            self.assertEqual(run("third.json"), 2)
            self.assertFalse(marker.exists())

    def test_cluster_items_use_clean_speech_and_reference_truth(self):
        import tempfile

        class FakeEmbedder:
            def __init__(self):
                self.lengths = []

            def embed(self, pcm):
                self.lengths.append(len(pcm))
                return (1.0, 0.0, 0.0)

        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            data = manifest()
            self.write_wav(root / "calibration" / "m-s2-01.wav", 40)
            (root / "calibration" / "m-s2-01.rttm").write_text(
                "SPEAKER m 1 0 35 <NA> <NA> spk-01 <NA> <NA>\n"
                "SPEAKER m 1 35 5 <NA> <NA> spk-02 <NA> <NA>\n",
                encoding="utf-8",
            )
            data["items"] = [i for i in data["items"] if i["id"] != "m-s2-02"]
            diar = root / "diar"
            diar.mkdir()
            (diar / "m-s2-01.json").write_text(json.dumps({"turns": [
                {"speakerKey": "s:0", "startMs": 0, "endMs": 35000},
                {"speakerKey": "s:1", "startMs": 35000, "endMs": 35500},
            ]}), encoding="utf-8")
            counts = {"noCleanSpeech": 0}
            fake = FakeEmbedder()
            items = self.R.cluster_items(data, root, diar, "calibration", fake, counts)
        self.assertEqual([(i.cluster_key, i.truth) for i in items], [("s:0", "spk-01")])
        self.assertEqual(counts["noCleanSpeech"], 1)
        self.assertEqual(fake.lengths, [30 * 16000 * 2])  # capped at 30 s of clean speech


if __name__ == "__main__":
    unittest.main()
