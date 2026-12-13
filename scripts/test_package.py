"""Exercise both archive layouts without requiring a specific host SDK."""
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import package


class PackageTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.binary = self.root / "input"
        self.binary.write_bytes(b"placeholder executable")
        self.files = self.root / "to archive"
        self.files.mkdir()
        self.zip = self.root / "build.zip"

    def test_windows_layout_and_repeatability(self):
        entry = package.stage(self.binary, "0.1.0", self.files, False)
        package.archive(self.files, self.zip, entry)
        with ZipFile(self.zip) as archive:
            self.assertEqual(archive.namelist(), ["FONT-LICENSE.txt", package.NAME + ".exe"])
            self.assertIn(b"Open Sans", archive.read("FONT-LICENSE.txt"))
            self.assertEqual(archive.read(entry.name), self.binary.read_bytes())
        saved = self.zip.read_bytes()
        (self.files / entry).touch()
        package.archive(self.files, self.zip, entry)
        self.assertEqual(self.zip.read_bytes(), saved)

    def test_macos_info_and_executable_permissions(self):
        with patch.object(package, "run") as sign:
            entry = package.stage(self.binary, "0.1.0", self.files, True)
            sign.assert_called_once()
        package.archive(self.files, self.zip, entry)
        with ZipFile(self.zip) as archive:
            self.assertEqual(entry.parts[0], package.TITLE + ".app")
            info = plistlib.loads(archive.read((entry.parents[1] / "Info.plist").as_posix()))
            notice = entry.parents[1] / "Resources" / "FONT-LICENSE.txt"
            self.assertIn(b"Open Sans", archive.read(notice.as_posix()))
            self.assertEqual(info["CFBundleExecutable"], entry.name)
            self.assertEqual(info["CFBundleShortVersionString"], "0.1.0")
            self.assertEqual(archive.getinfo(entry.as_posix()).external_attr >> 16 & 0o777, 0o755)

    def test_stale_or_broken_executable_cannot_pass(self):
        entry = package.stage(self.binary, "0.1.0", self.files, False)
        package.archive(self.files, self.zip, entry)
        extracted = self.root / "smoke test"
        with patch.object(subprocess, "run") as launch, patch("builtins.print"):
            launch.return_value = subprocess.CompletedProcess([], 0, b"")
            with self.assertRaises(RuntimeError):
                package.check(self.zip, entry, extracted, False)
            self.assertEqual(launch.call_args.args[0], [extracted / entry, "--smoke"])
            self.assertEqual(launch.call_args.kwargs["cwd"], extracted)
            launch.return_value = subprocess.CompletedProcess([], 1, b"smoke: ok\n")
            with self.assertRaises(subprocess.CalledProcessError):
                package.check(self.zip, entry, extracted, False)
