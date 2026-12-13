# Desktop builds

Open **Actions → Desktop builds**, choose the run for the commit you want, and download
the matching ZIP from Artifacts:

| File ending | Native build |
| --- | --- |
| `windows-x64.zip` | Windows x64 (MSVC in CI) |
| `macos-arm64.zip` | Apple Silicon, including M-series Macs |
| `macos-x64.zip` | Intel Mac |

Extract the archive before opening the application. No separate game assets or Rust
installation are required to run it. These are development builds, not installer
packages. The Windows executable is unsigned; macOS bundles are ad hoc signed but
not Developer ID signed or notarized. If your OS blocks a download, prefer a
local source build rather than disabling system protections.

The SHA-256 for each ZIP is in the workflow summary. Compare it with
`Get-FileHash PATH_TO_ZIP -Algorithm SHA256` on Windows or
`shasum -a 256 PATH_TO_ZIP` on macOS. The workflow retains artifacts for 14 days
(subject to repository policy); it never publishes a release.

## Rebuild locally

Use the native Rust toolchain (CI pins Rust 1.100.1), Python 3.10+ and the OS build
tools: Visual Studio C++ Build Tools with a Windows SDK for MSVC, or Xcode Command
Line Tools on macOS. Run from the checkout:

```powershell
# Windows
py -3 scripts/package.py
```

```sh
# macOS
python3 scripts/package.py
```

The script uses the locked Cargo dependencies, builds the release binary, then
extracts and tests the ZIP in a separate working directory before moving it and
its `.sha256` checksum into `dist/`. It normalizes ZIP order, timestamps and file
permissions. This is a repeatable procedure; it does not promise identical
compiler or linker output across OS image and SDK revisions.

## What the checks cover

- Each native job runs the Rust tests, builds a release, verifies the extracted
  macOS signature if applicable, then runs the **extracted executable** with
  `--smoke`. A nonzero exit, timeout or missing success marker fails the job.
- After the ZIP is uploaded, each native job also tries to capture a frame from
  the extracted app. If the runner has no accelerated context, macOS can use
  offscreen software CGL and Windows retries with a checksum-pinned Mesa
  llvmpipe driver in a disposable directory. The Windows ZIP itself is not
  modified. The summary and PNG filenames distinguish software previews from
  normal window captures. An unavailable display gives a warning rather than
  blocking packaging. A successful capture must show the Atrium and textured
  ground on **both** sides: a missing or invalid frame after a successful exit
  fails the job. A ZIP can exist before that check finishes, so always check
  the job result before distributing a build.
- The required Linux job checks desktop GLSL with the Khronos validator,
  launches the application under Xvfb using software OpenGL and
  checks that `--screenshot preview.png` produced a nonuniform image. The PNG is
  uploaded with the run. This is a rendering check, not a frame-rate benchmark.
- The packaging unit tests (`python -m unittest discover -s scripts`) use fixture
  bytes, not actual platform binaries. They check archive properties, not platform
  compatibility.

Before distributing a build, launch the extracted app normally on the intended
Windows or Mac hardware. Confirm the scene and controls are visible, resize the
window, exercise camera movement, run a collapse, pause, reset and switch scenes.
Confirm the app closes cleanly. A passing headless run does not verify hardware
graphics drivers, OS download policy or input responsiveness.
