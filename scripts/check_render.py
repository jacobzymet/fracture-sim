#!/usr/bin/env python3
"""Verify a real frame from a packaged app or a local build, outside the checkout."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from urllib.request import urlopen

from PIL import Image, ImageStat
from package import ROOT, NAME, TITLE, TARGETS, extract


def software_gl(work, extracted):
    """Ephemeral Windows CI driver, never included in the downloaded application."""
    url = ("https://github.com/pal1000/mesa-dist-win/releases/download/26.3.1/"
           "mesa3d-26.3.1-release-msvc.7z")
    expected = "64e84cf13d67dd354640bf443ed0445e6a83afd06a5729f0750b3744d633b3f1"
    with urlopen(url, timeout=45) as response:
        data = response.read(70 * 1024 * 1024)
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("The Windows Mesa archive did not match its pinned SHA-256")
    path = work / "mesa.7z"
    path.write_bytes(data)
    sevenzip = shutil.which("7z")
    if not sevenzip:
        raise RuntimeError("7-Zip is needed for the optional Windows Mesa test")
    subprocess.run([sevenzip, "e", "-y", "-o" + str(extracted), path,
                    "x64/opengl32.dll", "x64/libgallium_wgl.dll"], check=True, timeout=45)
    os.environ["GALLIUM_DRIVER"] = "llvmpipe"


def write_output(key, value):
    if os.getenv("GITHUB_OUTPUT"):
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
            out.write(f"{key}={value}\n")


def validate_atrium(frame):
    # A valid HUD can hide a missing scene. On software CGL an entire floor
    # triangle once disappeared, leaving solid sky in the lower-left corner.
    with Image.open(frame) as image:
        if image.format != "PNG" or image.width < 320 or image.height < 240:
            raise ValueError("Expected an application screenshot at least 320 by 240")
        pixels = image.convert("L")
        w, h = pixels.size
        for label, left, top, right, bottom, threshold in (
            ("atrium", 28, 32, 72, 65, 8.0),
            ("left ground", 5, 74, 16, 84, 0.8),
            ("right ground", 84, 74, 95, 84, 0.8),
        ):
            area = pixels.crop((w * left // 100, h * top // 100,
                                w * right // 100, h * bottom // 100))
            deviation = ImageStat.Stat(area).stddev[0]
            if deviation < threshold:
                raise ValueError(f"Missing {label}: luminance deviation {deviation:.2f}")
        return f"{w} × {h}"


def capture(binary, directory, platform):
    frame = directory / "preview.png"
    command = [binary, "--scene", "atrium", "--window", "1280x800", "--screenshot", frame]
    result = subprocess.run(command, cwd=directory, timeout=90,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    output = result.stdout.decode("utf-8", errors="replace")
    print(output, end="")
    result.check_returncode()
    if "Renderer: software CGL (offscreen)" in output.splitlines():
        platform += "-software-cgl"
    try:
        size = validate_atrium(frame)
    except (OSError, ValueError):
        write_output("invalid_frame", "true")
        if frame.is_file():
            shutil.copyfile(frame, ROOT / f"rejected-{platform}.png")
        raise
    print(f"{platform}: rendered {size}")
    shutil.copyfile(frame, ROOT / f"preview-{platform}.png")
    write_output("software_cgl", str(platform.endswith("-software-cgl")).lower())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="unpackaged application to run")
    parser.add_argument("--windows-mesa", action="store_true", help="probe with CI-only llvmpipe")
    args = parser.parse_args()
    if args.windows_mesa and (args.binary or os.name != "nt" or not os.getenv("GITHUB_ACTIONS")):
        parser.error("--windows-mesa is only for a packaged app on a Windows CI host")
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        if args.binary:
            capture(args.binary.resolve(), folder, "linux")
            return
        platform = TARGETS[os.environ["EXPECTED_HOST"]]
        mac = platform.startswith("macos")
        archive, = (ROOT / "dist").glob(f"*-{platform}.zip")
        packed = folder / "extracted"
        extract(archive, packed, mac)
        binary = (packed / (TITLE + ".app") / "Contents" / "MacOS" / NAME
                  if mac else packed / (NAME + ".exe"))
        if args.windows_mesa:
            software_gl(folder, packed)
            platform += "-llvmpipe"
        capture(binary, folder, platform)


if __name__ == "__main__":
    main()
