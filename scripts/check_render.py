#!/usr/bin/env python3
"""Capture and validate a real frame from the native package or a local binary."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile

from PIL import Image
from package import ROOT, NAME, TITLE, TARGETS, extract


def capture(binary, directory, platform):
    frame = directory / "preview.png"
    subprocess.run([binary, "--screenshot", frame], cwd=directory, timeout=90, check=True)
    with Image.open(frame) as image:
        if image.format != "PNG" or image.width < 320 or image.height < 240:
            raise ValueError("Expected an application screenshot at least 320 by 240")
        if image.convert("RGB").resize((128, 72)).getcolors(32) is not None:
            raise ValueError("Blank or nearly uniform application frame")
        print(f"{platform}: rendered {image.width} × {image.height}")
    shutil.copyfile(frame, ROOT / f"preview-{platform}.png")


def main():
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        if len(sys.argv) == 2:  # Linux: no desktop bundle, use the freshly built binary.
            capture(Path(sys.argv[1]).resolve(), folder, "linux")
        else:
            platform = TARGETS[os.environ["EXPECTED_HOST"]]
            mac = platform.startswith("macos")
            archive, = (ROOT / "dist").glob(f"*-{platform}.zip")
            packed = folder / "extracted"
            extract(archive, packed, mac)
            binary = (packed / (TITLE + ".app") / "Contents" / "MacOS" / NAME
                      if mac else packed / (NAME + ".exe"))
            capture(binary, folder, platform)


if __name__ == "__main__":
    main()
