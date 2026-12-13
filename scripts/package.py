#!/usr/bin/env python3
"""Build, zip, extract and smoke-test the native desktop application."""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import stat
import subprocess
import tempfile
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
NAME = "physics-destruction-sim"
TITLE = "Physics Destruction Sim"
TARGETS = {
    "x86_64-pc-windows-msvc": "windows-x64",
    "x86_64-pc-windows-gnu": "windows-x64",
    "aarch64-apple-darwin": "macos-arm64",
    "x86_64-apple-darwin": "macos-x64",
}


def run(*command, cwd=ROOT, **options):
    return subprocess.run(command, cwd=cwd, check=True, **options)


def stage(binary, version, folder, mac):
    """Return executable path relative to the ZIP root."""
    license_file = ROOT / "assets" / "FONT-LICENSE.txt"
    if not mac:
        shutil.copyfile(license_file, folder / license_file.name)
        path = Path(NAME + ".exe")
        shutil.copyfile(binary, folder / path)
        return path

    contents = Path(TITLE + ".app") / "Contents"
    path = contents / "MacOS" / NAME
    (folder / path.parent).mkdir(parents=True)
    resources = folder / contents / "Resources"
    resources.mkdir()
    shutil.copyfile(license_file, resources / license_file.name)
    shutil.copyfile(binary, folder / path)
    (folder / path).chmod(0o755)
    (folder / contents / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleName": TITLE,
        "CFBundleDisplayName": TITLE,
        "CFBundleExecutable": NAME,
        "CFBundleIdentifier": "com.jacobzymet.physics-destruction-sim",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "NSHighResolutionCapable": True,
        "LSMinimumSystemVersion": "11.0",
    }))
    # Ad hoc signing makes a locally runnable bundle, not a notarized release.
    run("codesign", "--force", "--sign", "-", "--timestamp=none", folder / contents.parent)
    return path


def archive(folder, destination, entry):
    """Normalize file order, timestamps and mode bits, including on Windows."""
    with ZipFile(destination, "w") as out:
        for path in sorted(folder.rglob("*")):
            if not path.is_file():
                continue
            relative = path.relative_to(folder)
            info = ZipInfo(relative.as_posix(), date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | (0o755 if relative == entry else 0o644)) << 16
            out.writestr(info, path.read_bytes(), compress_type=ZIP_DEFLATED, compresslevel=9)


def extract(zip_path, extracted, mac):
    if mac:
        run("ditto", "-x", "-k", zip_path, extracted)
        run("codesign", "--verify", "--strict", "--verbose=2", extracted / (TITLE + ".app"))
    else:
        with ZipFile(zip_path) as package:
            package.extractall(extracted)


def check(zip_path, entry, extracted, mac):
    extract(zip_path, extracted, mac)
    # Start outside the checkout so missing runtime assets fail the check.
    test = subprocess.run([extracted / entry, "--smoke"], cwd=extracted,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    output = test.stdout.decode("utf-8", errors="replace")
    print(output, end="")
    test.check_returncode()
    if "smoke: ok" not in output.splitlines():
        raise RuntimeError("The packaged application did not report a successful smoke test")


def main():
    host = next(s.split(": ", 1)[1] for s in subprocess.check_output(
        ["rustc", "-vV"], cwd=ROOT, text=True).splitlines() if s.startswith("host: "))
    if host not in TARGETS:
        raise SystemExit(f"Run this script on a Windows x64 or macOS host, not {host}.")
    if os.getenv("EXPECTED_HOST", host) != host:
        raise SystemExit(f"Wrong Rust toolchain for this runner: {host}")

    mac = host.endswith("-apple-darwin")
    if mac:
        os.environ["MACOSX_DEPLOYMENT_TARGET"] = "11.0"
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT))
    version = next(p["version"] for p in metadata["packages"] if p["name"] == NAME)
    run("cargo", "build", "--release", "--locked", "--target", host, "--bin", NAME)
    binary = Path(metadata["target_directory"]) / host / "release" / (NAME if mac else NAME + ".exe")
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    final = dist / f"{NAME}-{version}-{TARGETS[host]}.zip"
    with tempfile.TemporaryDirectory(dir=dist) as temp:
        temp = Path(temp)
        folder = temp / "package"
        folder.mkdir()
        entry = stage(binary, version, folder, mac)
        archive(folder, temp / final.name, entry)
        check(temp / final.name, entry, temp / "smoke test", mac)
        (temp / final.name).replace(final)

    sha = hashlib.sha256(final.read_bytes()).hexdigest()
    final.with_suffix(".zip.sha256").write_text(f"{sha}  {final.name}\n", encoding="ascii")
    print(f"{final.name}  SHA-256: {sha}")
    if os.getenv("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            summary.write(f"**{final.name}**: extracted and passed headless smoke test.\n\n"
                          f"SHA-256: `{sha}`\n")


if __name__ == "__main__":
    main()
