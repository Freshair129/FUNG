"""The URL download stops before it fills the disk. No network, no yt-dlp."""
import importlib.util
from pathlib import Path
import tempfile
import types
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("fung_fetch", Path(__file__).resolve().parents[1] / "scripts/fetch_media.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)

MIB = 1024 * 1024


class FakeDownloader:
    """Reports progress the way yt-dlp does, through the caller's hook."""
    reports = 0

    def __init__(self, options): self.options = options
    def __enter__(self): return self
    def __exit__(self, *args): return False
    def prepare_filename(self, info): return str(Path(self.options["outtmpl"]).parent / "a.m4a")
    def extract_info(self, url, download):
        if download:
            for _ in range(3):
                FakeDownloader.reports += 1
                for hook in self.options["progress_hooks"]:
                    hook({"status": "downloading", "downloaded_bytes": 1})
            Path(self.prepare_filename(None)).write_bytes(b"audio")
        return {"id": "a", "duration": 1}


class DiskSpaceTests(unittest.TestCase):
    def run_worker(self, free_bytes):
        FakeDownloader.reports = 0
        yt_dlp = types.ModuleType("yt_dlp")
        yt_dlp.YoutubeDL = FakeDownloader
        utils = types.ModuleType("yt_dlp.utils")
        utils.DownloadError = type("DownloadError", (Exception,), {})
        usage = iter(types.SimpleNamespace(free=free) for free in free_bytes)
        with tempfile.TemporaryDirectory() as root, \
                patch.dict("sys.modules", {"yt_dlp": yt_dlp, "yt_dlp.utils": utils}), \
                patch.object(worker.shutil, "disk_usage", lambda path: next(usage)), \
                patch("sys.argv", ["fetch_media.py", "https://example.test/a", "--dest-dir", root,
                                   "--min-free-bytes", str(256 * MIB)]):
            return worker.main()

    def test_download_stops_as_soon_as_the_reserve_is_reached(self):
        with self.assertRaisesRegex(SystemExit, "พื้นที่ดิสก์ไม่พอ"):
            self.run_worker([300 * MIB, 255 * MIB])
        self.assertEqual(FakeDownloader.reports, 2)

    def test_download_with_enough_space_finishes(self):
        self.assertEqual(self.run_worker([300 * MIB] * 3), 0)


if __name__ == "__main__":
    unittest.main()
