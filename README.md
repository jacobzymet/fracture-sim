# Physics Destruction Sim

A native 3D block sandbox for Windows and macOS. Click to launch a sphere, drag to look around, and slow time to watch separate pieces fall and collide. Everything runs locally. There is no server, login, or runtime asset download.

## Run

Download the ZIP for your computer from [Desktop builds](https://github.com/jacobzymet/physics-destruction-sim/actions/workflows/desktop.yml), **extract it**, then open the Windows executable or the macOS app. Choose **macOS ARM64** for an M-series Mac. These are development builds; [packaging notes](docs/packaging.md) cover signing, verification, and local packaging.

To run from source with [stable Rust](https://www.rust-lang.org/tools/install) and the platform's native build tools:

```sh
cargo run --locked --release
```

Use an up-to-date desktop OpenGL driver with instancing (OpenGL 3.3 or later). On macOS the renderer uses the operating system's OpenGL framework. A remote or virtual desktop without graphics acceleration may still run the tests but not open a window. No separate physics library is needed.

## First run

Pick **Screen wall** and click the blocks to try a hit. Change **Sphere size**, reset, and repeat. In **Atrium** or **Viaduct**, compare the number of directly fractured blocks with the additional blocks that lost support. The **Terraces** preset is the largest.

| Action | Mouse / keyboard |
| --- | --- |
| Launch | Click in the view |
| Orbit | Drag with the left or right button, or use the arrow keys |
| Pan | Shift-drag or middle-drag |
| Zoom / fit scene | Scroll or `+` / `-` · `F` to fit |
| Adjust radius | Drag the size slider, use its buttons, or press `[` / `]` |
| Pause / resume | `Space` |
| Pause and advance one physics tick | `.` |
| Cycle 1×, 0.5×, 0.25×, 0.1× | `T` |
| Reset blocks, preserving view and settings | `R` |
| Switch preset | `1`–`4` |
| Hide / restore interface | `H` |
| Open controls | `?` or `F1` · `Esc` to close |

A launch while paused waits for the next step or resume. The controls guide temporarily stops the simulation.

## What the numbers mean

| Preset | Blocks | Initial collision boxes |
| --- | ---: | ---: |
| 1 · Atrium | 41,568 | 196 |
| 2 · Viaduct | 16,364 | 178 |
| 3 · Screen wall | 9,566 | 24 |
| 4 · Terraces | 189,390 | 719 |

**Blocks** is the original number of occupied cells, including interiors. **Fractured** counts cells detached by the impact rule. **Unsupported** counts the extra cells released by loss of support. Both are cumulative since reset. **Awake** counts moving or not-yet-sleeping rigid bodies, including spheres, not individual cells. **FPS** is the measured display rate.

A grid stores every block. On an impact the simulator removes a local group of cells and searches the remaining bonds from the base upward. Vertical paths carry support; sideways transfers are limited. Sections without a path fall in smaller groups near the impact and larger groups away from it. Rapier handles gravity, collision, friction, rotation and sleep at a fixed 90 ticks per simulated second. A slow display can slow simulation time rather than taking unstable long steps.

A structure of 189,390 cells is **not** 189,390 independent moving rigid bodies. Adjacent cells share collision boxes while anchored. Detached groups act as rigid pieces and do not individually fracture again. The simulator keeps up to 1,800 debris bodies, preferring to retire sleeping pieces first, and up to 14 spheres. The figures use game units and a simplified support rule, not calibrated material properties or an engineering safety model.

## Verify

```sh
cargo test --release --locked
cargo run --release --locked -- --smoke
cargo run --release --locked -- --scene viaduct --demo --ticks 60 --window 1440x900 --screenshot preview.png
```

The smoke run needs no display. It launches one sphere in each preset, advances 135 steps, checks that blocks detached, and checks bookkeeping and finite positions. It reports physics-only timings, **not FPS**. The screenshot command uses the actual renderer, saves a PNG and exits. On a Mac VM that offers only a software OpenGL format it renders the same scene and interface into an offscreen framebuffer. This verifies the rendering path, not interactive window support. Use `--clean` to hide the interface, or omit `--demo` to capture the initial state. Preset arguments: `atrium`, `viaduct`, `wall`, `terraces`.

Built with Rust, [Rapier](https://rapier.rs/), [Miniquad](https://github.com/not-fl3/miniquad) and embedded [Open Sans subsets](assets/FONT-LICENSE.txt).
