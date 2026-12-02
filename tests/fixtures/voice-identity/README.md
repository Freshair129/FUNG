# Voice identity worker fixtures

Synthetic examples of the `scripts/speaker_embedding.py` stdin/stdout contract in
[`contracts/voice-identity-v1.yaml`](../../../contracts/voice-identity-v1.yaml).
The vectors are made up and four-dimensional on purpose; they are not real voice
data and must never be replaced with real embeddings. Model revision and hash
placeholders are pinned in P2.

The worker exists from P3b (`scripts/speaker_embedding.py`). Frames after the
header line are a 4-byte little-endian length followed by that many PCM bytes,
one per span in header order. `npm run test:voice-identity-worker` checks the
contract with a fake embedder; it never loads a model.

`model.sha256` is the snapshot digest from `snapshot_digest()`: SHA-256 over
`name<TAB>sha256<LF>` for every file the loader reads (sorted by name), so a
swapped config or checkpoint is caught, not only the weights. Values for the
two P2 candidates, computed 2026-12-03 from the downloaded pinned snapshots:

| Model | Revision | Snapshot digest |
| --- | --- | --- |
| `pyannote/wespeaker-voxceleb-resnet34-LM` | `837717ddb9ff5507820346191109dc79c958d614` | `0b11bd535e033b7072a5f64e3964ae16d22ced01babe44129354de0c5ad3cdf5` |
| `speechbrain/spkrec-ecapa-voxceleb` | `0f99f2d0ebe89ac095bcc5903c4dd8f72b367286` | `1f6ddb3cb4f5cd6f8a8fa105e0714a654f29330090509589defa834f7b3dcb6e` |

A manual run of the worker with the C1 snapshot on synthetic tones (no human
voice) returned 256-dimension vectors, `AUDIO_TOO_SHORT` for a 2 s span and
`MODEL_INCOMPATIBLE` for a wrong digest. The C2 path has not been run, because
`speechbrain` is not installed.
