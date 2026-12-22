"""OpenThai Edge ASR engine (ONNX, CPU) shared by the batch and live workers.

The model is a 33 M parameter FastConformer-TDT network exported to ONNX by its
publisher. This module re-implements the model's log-mel front end and its
greedy TDT decoding with NumPy and onnxruntime, so the FUNG Python runtime needs
no PyTorch and no extra packages: numpy and onnxruntime already ship with
faster-whisper. The SentencePiece tokenizer is read directly from its protobuf
file for the same reason.

Model directory layout (staged by scripts/stage_openthai_edge.ps1):

    encoder.onnx  decoder_joint.onnx  frontend.npz  meta.json  tokenizer.model

The model is licensed under the OpenThai Community License 1.0 (see the LICENSE
and NOTICE files that the stage script copies next to the model).
"""

from __future__ import annotations

import json
import os

import numpy as np

SAMPLE_RATE = 16000
# Below this RMS (full scale = 1.0) a piece is treated as digital silence.
# Keep it near zero: a weak microphone records real speech at 0.0003-0.0006,
# and the model itself returns no text for noise and hum.
SILENCE_RMS = 0.0001
# Batch windows: long audio is cut near quiet points so words are not split.
BATCH_WINDOW_S = 30.0
BATCH_SEARCH_S = 3.0

REQUIRED_FILES = (
    "encoder.onnx",
    "decoder_joint.onnx",
    "frontend.npz",
    "meta.json",
    "tokenizer.model",
)


def validate_model_dir(model_dir: str) -> None:
    if not os.path.isdir(model_dir):
        raise RuntimeError(
            f"OpenThai Edge model directory is missing: {model_dir}. "
            "Run scripts/stage_openthai_edge.ps1 first."
        )
    missing = [name for name in REQUIRED_FILES if not os.path.isfile(os.path.join(model_dir, name))]
    if missing:
        raise RuntimeError(f"OpenThai Edge model files are missing: {', '.join(missing)}")


def _read_varint(data: bytes, pos: int):
    result = 0
    shift = 0
    while True:
        byte = data[pos]
        pos += 1
        result |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return result, pos
        shift += 7


def read_sentencepiece_pieces(path: str):
    """Return [(piece, type)] from a SentencePiece ModelProto without the library."""
    with open(path, "rb") as handle:
        data = handle.read()
    pieces = []
    pos = 0
    while pos < len(data):
        key, pos = _read_varint(data, pos)
        field, wire = key >> 3, key & 7
        if wire == 0:
            _, pos = _read_varint(data, pos)
        elif wire == 1:
            pos += 8
        elif wire == 5:
            pos += 4
        elif wire == 2:
            length, pos = _read_varint(data, pos)
            chunk = data[pos : pos + length]
            pos += length
            if field == 1:
                text, ptype = "", 1
                cpos = 0
                while cpos < len(chunk):
                    ckey, cpos = _read_varint(chunk, cpos)
                    cfield, cwire = ckey >> 3, ckey & 7
                    if cwire == 2:
                        clen, cpos = _read_varint(chunk, cpos)
                        if cfield == 1:
                            text = chunk[cpos : cpos + clen].decode("utf-8")
                        cpos += clen
                    elif cwire == 0:
                        value, cpos = _read_varint(chunk, cpos)
                        if cfield == 3:
                            ptype = value
                    elif cwire == 5:
                        cpos += 4
                    elif cwire == 1:
                        cpos += 8
                    else:
                        raise ValueError("unsupported tokenizer wire type")
                pieces.append((text, ptype))
        else:
            raise ValueError("unsupported tokenizer wire type")
    return pieces


class Tokenizer:
    """Decode-only SentencePiece (unigram) tokenizer."""

    NORMAL, UNKNOWN, CONTROL, USER_DEFINED, UNUSED, BYTE = 1, 2, 3, 4, 5, 6

    def __init__(self, path: str):
        self.pieces = read_sentencepiece_pieces(path)

    def decode(self, ids) -> str:
        out = bytearray()
        for token in ids:
            if token < 0 or token >= len(self.pieces):
                continue
            text, ptype = self.pieces[token]
            if ptype in (self.CONTROL, self.UNUSED):
                continue
            if ptype == self.BYTE and text.startswith("<0x") and text.endswith(">"):
                out.append(int(text[3:-1], 16))
            elif ptype == self.UNKNOWN:
                out.extend(" ⁇ ".encode("utf-8"))
            else:
                out.extend(text.replace("▁", " ").encode("utf-8"))
        return out.decode("utf-8", errors="replace").strip()


def rms(samples: np.ndarray) -> float:
    if samples.size == 0:
        return 0.0
    return float(np.sqrt(np.mean(np.square(samples, dtype=np.float64))))


class OpenThaiEdge:
    def __init__(self, model_dir: str, threads: int | None = None):
        validate_model_dir(model_dir)
        import onnxruntime as ort

        with open(os.path.join(model_dir, "meta.json"), "r", encoding="utf-8") as handle:
            self.meta = json.load(handle)
        if self.meta.get("sample_rate") != SAMPLE_RATE:
            raise RuntimeError("OpenThai Edge model is not a 16 kHz model")
        frontend = np.load(os.path.join(model_dir, "frontend.npz"), allow_pickle=False)
        self.filterbank = frontend["fb"].astype(np.float32)
        n_fft, win = self.meta["n_fft"], self.meta["win"]
        self.window = np.zeros(n_fft, np.float32)
        left = (n_fft - win) // 2
        self.window[left : left + win] = frontend["window"]
        self.tokenizer = Tokenizer(os.path.join(model_dir, "tokenizer.model"))

        if threads is None:
            configured = os.environ.get("FUNG_OPENTHAI_THREADS")
            threads = int(configured) if configured else min(4, os.cpu_count() or 1)
        encoder_options = ort.SessionOptions()
        encoder_options.intra_op_num_threads = max(1, threads)
        self.encoder = ort.InferenceSession(
            os.path.join(model_dir, "encoder.onnx"), encoder_options, providers=["CPUExecutionProvider"]
        )
        decoder_options = ort.SessionOptions()
        decoder_options.intra_op_num_threads = 1
        self.decoder = ort.InferenceSession(
            os.path.join(model_dir, "decoder_joint.onnx"), decoder_options, providers=["CPUExecutionProvider"]
        )
        self.blank = self.meta["blank_id"]
        self.durations = self.meta["durations"]
        self.max_symbols = self.meta["max_symbols"]

    def features(self, audio: np.ndarray) -> np.ndarray:
        meta = self.meta
        n_fft, hop = meta["n_fft"], meta["hop"]
        x = audio.astype(np.float32)
        frames = len(x) // hop + 1
        x = np.concatenate([x[:1], x[1:] - meta["preemph"] * x[:-1]])
        pad = n_fft // 2
        x = np.pad(x, (pad, pad), mode="reflect")
        windowed = np.lib.stride_tricks.sliding_window_view(x, n_fft)[::hop] * self.window
        spectrum = np.fft.rfft(windowed, axis=1)
        power = spectrum.real.astype(np.float32) ** 2 + spectrum.imag.astype(np.float32) ** 2
        mel = np.log(power @ self.filterbank.T + meta["log_guard"])[:frames]
        mean = mel.mean(0, keepdims=True)
        std = np.sqrt(((mel - mean) ** 2).sum(0, keepdims=True) / max(len(mel) - 1, 1)) + 1e-5
        return ((mel - mean) / std).T[None].astype(np.float32)

    def transcribe_piece(self, audio: np.ndarray) -> str:
        """Greedy TDT decode of one piece (a few seconds up to ~30 s)."""
        if audio.size < SAMPLE_RATE // 10 or rms(audio) < SILENCE_RMS:
            return ""
        feats = self.features(audio)
        encoded, encoded_len = self.encoder.run(
            None, {"audio_signal": feats, "length": np.array([feats.shape[2]], np.int64)}
        )
        total = int(encoded_len[0])
        meta = self.meta
        h = np.zeros((meta["pred_layers"], 1, meta["pred_hidden"]), np.float32)
        c = np.zeros_like(h)
        token = np.array([[self.blank]], np.int32)
        one = np.array([1], np.int32)
        n_dur = len(self.durations)
        out = []
        t = 0
        while t < total:
            frame = encoded[:, :, t : t + 1]
            added = 0
            while added < self.max_symbols:
                logits, _, h2, c2 = self.decoder.run(
                    None,
                    {
                        "encoder_outputs": frame,
                        "targets": token,
                        "target_length": one,
                        "input_states_1": h,
                        "input_states_2": c,
                    },
                )
                vector = logits[0, 0, 0]
                best = int(vector[:-n_dur].argmax())
                skip = self.durations[int(vector[-n_dur:].argmax())]
                if best != self.blank:
                    out.append(best)
                    h, c = h2, c2
                    token = np.array([[best]], np.int32)
                elif skip == 0:
                    added = self.max_symbols
                    break
                added += 1
                t += skip
                if skip != 0:
                    break
            if added == self.max_symbols:
                t += 1
        return self.tokenizer.decode(out)

    def transcribe_long(self, audio: np.ndarray):
        """Split long audio at quiet points; return [(start_ms, end_ms, text)]."""
        window = int(BATCH_WINDOW_S * SAMPLE_RATE)
        search = int(BATCH_SEARCH_S * SAMPLE_RATE)
        step = SAMPLE_RATE // 10
        segments = []
        start = 0
        while start < len(audio):
            end = min(start + window, len(audio))
            if end < len(audio):
                lo = max(start + 1, end - search)
                frames = [(rms(audio[i : i + step]), i) for i in range(lo, end - step, step)]
                if frames:
                    end = min(frames)[1] + step // 2
            text = self.transcribe_piece(audio[start:end])
            if text:
                segments.append((round(start * 1000 / SAMPLE_RATE), round(end * 1000 / SAMPLE_RATE), text))
            start = end
        return segments


def read_wav_16k_mono(path: str) -> np.ndarray:
    import wave

    with wave.open(path, "rb") as source:
        if source.getnchannels() != 1 or source.getsampwidth() != 2 or source.getframerate() != SAMPLE_RATE:
            raise ValueError("audio must be 16 kHz mono 16-bit PCM WAV")
        raw = source.readframes(source.getnframes())
    return np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0


def _resample(samples: np.ndarray, source_rate: int) -> np.ndarray:
    """Windowed-sinc low-pass, then pick the 16 kHz sample positions."""
    if source_rate == SAMPLE_RATE or samples.size == 0:
        return samples
    cutoff = SAMPLE_RATE / source_rate
    if cutoff < 1:
        half = int(np.ceil(16 / cutoff))
        taps = np.sinc(cutoff * np.arange(-half, half + 1)) * np.hamming(2 * half + 1)
        taps /= taps.sum()
        samples = np.convolve(samples, taps)[half : half + samples.size]
    count = int(round(samples.size * cutoff))
    positions = np.arange(count) / cutoff
    return np.interp(positions, np.arange(samples.size), samples).astype(np.float32)


def decode_any_audio(path: str) -> np.ndarray:
    """16 kHz mono float32 from any media file.

    16-bit PCM WAV (what live capture writes) is handled here; importing the
    staged decoder for it has hung the live worker inside the app.
    """
    if path.lower().endswith(".wav"):
        import wave

        try:
            with wave.open(path, "rb") as source:
                if source.getsampwidth() == 2:
                    channels, rate = source.getnchannels(), source.getframerate()
                    raw = source.readframes(source.getnframes())
                    audio = np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0
                    if channels > 1:
                        audio = audio.reshape(-1, channels).mean(axis=1)
                    return _resample(audio, rate)
        except (wave.Error, EOFError):
            pass  # not plain PCM: let the staged decoder try
    from faster_whisper.audio import decode_audio

    return np.asarray(decode_audio(path, sampling_rate=SAMPLE_RATE), dtype=np.float32)


def pack_segment(start_ms: int, end_ms: int, text: str) -> dict:
    # The model gives no per-segment confidence; None matches the other Thai engines.
    return {"startMs": start_ms, "endMs": end_ms, "text": text, "confidence": None}


__all__ = [
    "OpenThaiEdge",
    "Tokenizer",
    "decode_any_audio",
    "pack_segment",
    "read_sentencepiece_pieces",
    "read_wav_16k_mono",
    "validate_model_dir",
]
