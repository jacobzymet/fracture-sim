# Fracture guide

A native 3D block sandbox for Windows and macOS. Fly between towers or orbit the scene, launch a sphere from your viewpoint, and slow time to watch the pieces fall and collide. Everything runs locally. There is no server, login, or runtime asset download.

## Run

Download the ZIP for your computer from [Desktop builds](https://github.com/jacobzymet/fracture-sim/actions/workflows/desktop.yml), **extract it**, then open the Windows executable or the macOS app. Choose **macOS ARM64** for an M-series Mac. These are development builds; [packaging notes](packaging.md) cover signing, verification, and local packaging.

To run from source with [stable Rust](https://www.rust-lang.org/tools/install) and the platform's native build tools:

```sh
cargo run --locked --release
```

Use an up-to-date desktop OpenGL driver with instancing (OpenGL 3.3 or later). On macOS the renderer uses the operating system's OpenGL framework. A remote or virtual desktop without graphics acceleration may still run the tests but not open a window. No separate physics library is needed.

## First run

Click anywhere on the structure, wait a moment, then press `L`. Select **First break** to pause as the blocks separate. Drag to orbit around that moment, then use **Back to live** to pick up where you left off. Hover over a control for a short explanation.

Click the scene name or press `Tab`. Each preview is a real view of that scene. Use the up and down arrows to switch categories and left and right to browse within a category. Press `B` in the picker to switch block size, then `Enter` to open the highlighted scene. Try **Screen wall** for a first impact, **Balance** to watch a stack tumble, or **City Skyline** for the new playable arrangement of 18 abstract towers. **Fine** (the default) uses blocks half as wide, tall, and deep. The building keeps its size and gets eight times as many independently breakable cells. Choose **Standard** in the scene picker if you prefer a faster response on a slower computer. Select a preset to apply a change, or close the picker to cancel.

| Action | Mouse / keyboard |
| --- | --- |
| Launch from your viewpoint | Click in the orbit view, or click while looking around in first person |
| First person / orbit | `V` or the camera button in the header |
| Fly where you look | `W` moves along your view, including up and down. `S` reverses it. `A` / `D` strafe horizontally. |
| Descend / ascend · move faster | `Q` / `E` · hold `Shift` |
| Free the cursor / resume mouse look | `Esc` or right-click · click the view to resume |
| Orbit | Drag with the left or right button, or use the arrow keys |
| Pan | Shift-drag or middle-drag |
| Zoom / fit scene | Scroll or `+` / `-` · `F` to fit |
| Adjust size | Drag Size, press `[` / `]`, or scroll in first person |
| Adjust launch speed | Drag Speed or use `J` / `K` |
| Adjust sphere weight | Drag Weight or use `N` / `M` |
| Burst: Off, 1, 2, 3 | Press `B` in the live view, or click a level in the lower bar |
| Restore one slider / all sphere settings | Right-click its track / press `Backspace` (also sets Burst to Off) |
| Pause / resume | `Space` |
| Pause and advance one physics tick | `.` |
| Cycle 1×, 0.5×, 0.25×, 0.1× | `T` |
| Reset blocks, keeping the view unless it would be inside a rebuilt wall | `R` |
| Start over in this scene, including camera, sphere and clock | `Shift` + `R` or Shift-click Reset |
| Review latest launch / back to live | `L` |
| Choose a scene | `Tab`, then click a tile or use arrows and `Enter`. `Esc` cancels. |
| Change block detail | In Scenes, click Standard / Fine or press `B`, then choose a scene or press `Enter` |
| Previous / next scene | Header arrows or `Page Up` / `Page Down` |
| Jump to the first ten scenes | `1`–`9`, then `0` for Vaulted hall |
| Collapse / restore bottom controls | `C` or the chevron on the right |
| Hide / restore interface | `H` |
| Mute / unmute sound | `U` or the speaker icon in the header |
| Open controls | `?` or `F1` · `Esc` to close |

Movement keys enter first person automatically. Look up and hold `W` to climb, or look down and hold `W` to descend. Hold `Shift` to fly 3.25 times as fast. Release the movement keys to hover. You can fly over a building or through a large enough opening, but not through intact blocks or below ground.

**Burst** changes what happens on the next launch. Off keeps the solid sphere. Levels 1–3 make it pop on contact, leaving a brief spray of amber flecks. Higher levels change more nearby tiles on contact with a block. These are stylized game effects, not an explosion model. The selection never changes spheres already in flight. In the scene picker, the same B key switches block detail instead.

Speed and Weight are independent game multipliers for the **next** sphere. Click, drag or scroll on any slider. `T` changes the flow of time, not the speed of a new launch. You can move the camera while paused. A launch while paused waits for the next step or resume. Opening either the controls guide or scene picker temporarily stops the simulation. Switching scenes starts a fresh sandbox, keeping your sphere settings, time scale and pause setting.

## Gravity tabletop

Press `G` for a separate tabletop. Press `Space` to play. Try the domino spiral (`1`), a seesaw with two balanced stacks and one loose tile (`2`), a cascade of 72 blocks (`3`), two weighted frames (`4`), or a measured drop (`5`). In Ballast, both frames have the same size, tilt and total mass. One carries its ballast at the center, the other off to one side. The amber dots follow each computed center of mass. Only the floor, ramps, stands and pads are fixed.

In **Drop**, two toy cubes with a tenfold mass difference fall 2.4 metres from rest. Gravity is 9.80665 m/s², with no drag. They land together, but one pad returns more energy than the other, so the bounces separate. The tray rims catch the cubes as they roll to rest. The release-to-contact calculation predicts 0.700 seconds; tests measure the same time to the nearest frame. Before contact, the largest tested error is 1.4 millimetres. This is a controlled toy experiment, not a material model for the sandbox. The tiles move through gravity and contact, not scripted animation.

Drag to orbit, Shift-drag to pan, and press `F` to fit. Slow down with `T`, scrub the bottom track to pause, or press `,` and `.` to step through individual frames. `R` rewinds the run without discarding the recording. Choosing a layout starts a fresh run. Your sandbox waits unchanged until you return with `G` or **Sandbox**.

The tabletop solves contacts twice per 90 Hz tick, or four times in the calibrated drop. It stores each dynamic body's transform once per tick, in a packed 28-byte record, until the pieces settle or the recording reaches 24 seconds. Fixed pieces do not consume history and each part of a rigid assembly shares one recorded pose. The tabletop runs on a dedicated single-worker pool. To catch thin surfaces, the tabletop checks the swept paths of fast-moving blocks between ticks. Sandbox debris instead uses predictive contacts that look ahead by each pair's relative motion, which stays cheap when hundreds of pieces land in one pile. Visual-only pieces beyond the sandbox’s physics budget are not covered. Replaying restores those transforms rather than repeating the calculation. Between ticks, the renderer smooths tile positions and rotations. In the main sandbox it also smooths compatible block poses, but snaps to the new state when the arrangement changes. Drawn poses never change simulation results.

## City Skyline

Press `Tab` and pick **City Skyline** in the **High-rises** row, or press `8` to open it directly. Inside the gallery, `Home` highlights City Skyline and `Enter` opens it. Broad stepped shapes sit alongside extremely narrow spires. These are solid toy-block stacks, not models of real buildings. Choose **Standard** if loading or frame rate is a concern.

Hold **Shift** to cross town faster while flying. `F` returns to the original overview and `V` switches between orbit and fly.

## Instant replay

Once a launch has started, choose **Replay** or press `L`. The live sandbox waits. You can move the camera, even in first person, without changing the simulation.

| In replay | Control |
| --- | --- |
| Go to any moment and pause | Drag the timeline |
| Pause at the first fracture, marked by a triangle | **First break**, if any blocks broke |
| Go back / forward one recorded frame | `,` / `.` or the two buttons at bottom right |
| Rewind / play or pause / change playback speed | `R` / `Space` / `T` |
| Restore the live camera, time scale and pause state | **Back to live** or `L` |

Replay stores the most recent launch in memory, starting just before the sphere appears. It samples 30 times per simulated second, with extra frames for fractures. Motion is smoothed between compatible samples. The recording ends after 12 simulated seconds, when movement stops, or when the history reaches its 36 MiB data budget or frame limit. No video files are created. A new launch replaces the old recording; rebuilding, switching scenes or changing block detail clears it.

## What the numbers mean

| Preset | CLI name | Standard | Fine | Initial collision boxes |
| --- | --- | ---: | ---: | ---: |
| 1 · Atrium | `atrium` | 41,568 | 332,544 | 196 |
| 2 · Viaduct | `viaduct` | 16,364 | 130,912 | 178 |
| 3 · Screen wall | `wall` | 9,566 | 76,528 | 24 |
| 4 · Terraces | `terraces` | 189,390 | 1,515,120 | 719 |
| 5 · North tower | `tower` | 236,020 | 1,888,160 | 1,683 |
| 6 · The spire | `spire` | 267,620 | 2,140,960 | 2,177 |
| 7 · Skybridges | `skybridges` | 301,164 | 2,409,312 | 2,429 |
| 8 · City Skyline | `skyline` | 2,656,550 | 21,252,400 | — |
| 9 · Aqueduct | `aqueduct` | 131,197 | 1,049,576 | 550 |
| 10 · Vaulted hall | `hall` | 102,840 | 822,720 | 619 |
| 11 · Rotunda | `rotunda` | 164,840 | 1,318,720 | 2,127 |
| 12 · Balance | `balance` | 43,281 | 346,248 | 43 |

**Blocks** is the original number of occupied cells, including interiors. **Fractured** counts cells detached by the impact rule. **Unsupported** counts the extra cells released by loss of support. Both are cumulative since reset. **Awake** counts moving or not-yet-sleeping rigid bodies, including spheres, not individual cells. **FPS** is the measured display rate.

A grid stores every block. On an impact the simulator removes a local group of cells and checks which remaining bonds still connect to the base. Larger Fine scenes precompute these paths when the scene loads. Small changes then update just the affected paths and nearby collision and drawing surfaces, with a full search for large changes. Vertical paths carry support; sideways transfers are limited. A separate game rule compares a damaged layer with its original pattern. A narrow or badly one-sided remnant can release the upper stack even if one connection remains, and the freed pieces lean together as they begin to fall. Sections without a path fall in smaller groups near the impact and larger groups away from it. Rapier handles gravity, collision, friction, rotation and sleep at a fixed 90 ticks per simulated second. A slow display can slow simulation time rather than taking unstable long steps.

City Skyline's 21,252,400 fine cells are **not** 21 million independent moving rigid bodies. While anchored, adjacent blocks share collision boxes and larger drawing surfaces. The shader preserves every exposed cell joint. Skyline stores its separate lots independently to reduce work for large scenes. Large falling groups can crack a second time when a collision abruptly slows them. Each new piece keeps its share of the original cells and mass, its orientation and its motion. This does not increase the Fractured or Unsupported counts. The contact solver handles up to 1,024 debris groups and 14 spheres. Beyond that budget, smaller fragments keep their geometry and continue to tumble on simpler paths until they reach the floor. Those visual fragments remain in the scene and replay, but don't interact with other bodies or count as **Awake**. Resetting the scene clears both kinds of debris. The figures use game units and a simplified support rule, not calibrated material properties or an engineering safety model.

### Performance

For a local CPU benchmark of the passive scenes, run `cargo run --release --locked --example gravity_profile -- 8`. This reports median and 95th-percentile tick times in microseconds after 32 warm-up ticks, without creating a window. In a comparison made before continuous block contacts were enabled, against `e3f06d5` on a Linux Xeon cloud machine pinned to two logical CPUs, the median of three five-repeat batches was:

| Passive scene | Median tick before → after | 95th percentile before → after |
| --- | ---: | ---: |
| Dominoes | 242 → 206 µs | 762 → 604 µs |
| Seesaw | 651 → 550 µs | 2,669 → 1,180 µs |
| Cascade | 721 → 601 µs | 1,733 → 1,402 µs |

Host scheduling and contact order vary. These are CPU timings for the passive scenes, not gameplay FPS or measurements from a Windows or Mac GPU.

On a machine with two or more available CPU cores, scene preparation and the physics solver share two worker threads. Separate groups of blocks can run in parallel. A pile that is all touching may still require mostly sequential work. Larger grids reuse matching layers and only revisit the parts where paths can change. Skyline builds its individual lots in parallel rather than refining all the empty streets as well.

Drawing uses instanced OpenGL on the graphics thread, with the GPU handling materials, joints between tiles and shadows on a hardware-accelerated desktop. Physics runs on the CPU. The app gives physics about 12 ms per frame at 60 Hz and allows up to 40 ms on slower displays before returning to input. A single long step still runs to completion. This can slow game time during a busy collapse; it does not delete steps from a recording, change the tick length or discard debris.

## Verify

```sh
cargo test --release --locked
cargo run --release --locked -- --smoke
cargo run --release --locked --example profile
cargo run --release --locked --example profile -- --stress
cargo run --release --locked -- --scene skyline --first-person
cargo run --release --locked -- --scene tower --detail standard
cargo run --release --locked -- --scene wall --burst 3 --demo --ticks 19
cargo run --release --locked -- --scene balance --demo --ticks 143 --window 1280x800 --screenshot preview.png
```

The smoke run needs no display. It launches one sphere in each preset at both detail levels, advances 135 steps, checks that blocks detached, and checks bookkeeping and finite positions. It reports physics-only timings, **not FPS**. The profile example separates setup, collider counts, grouping work, impact cost, peak awake bodies and secondary splits for the same short runs. These are example workloads, not worst-case limits.

For a longer comparison, run the profile with `--stress`. The first five rows each time 270 steps in Fine detail. The last two run 420 steps with 20 repeated inputs cycling through all four modes. Every row checks that fixed and detached geometry still accounts for every starting tile. `edits` sums the time of ticks that changed the grid; `p95_tick` is the 95th percentile of all step times. Compare multiple runs on the same machine with the same settings. The setup, validation and rendering costs are not part of `elapsed`.

After changing scene layouts, build the release application and run `cargo run --release --locked --example gallery` on a desktop with graphics support to refresh the embedded preview sheet. Rebuild the app to include it. The scene browser never needs to load twelve simulations at runtime.

The screenshot command uses the actual renderer, saves a PNG and exits. On a Mac VM that offers only a software OpenGL format it renders the same scene and interface into an offscreen framebuffer. This verifies the rendering path, not interactive window support. Use `--burst off|1|2|3` to preset the effect, `--first-person` to start at street level with a free cursor, `--clean` to hide the interface, or omit `--demo` to capture the initial state. `--scene` accepts the names in the table or numbers `1` to `12`.

Built with Rust, [Rapier](https://rapier.rs/), [Miniquad](https://github.com/not-fl3/miniquad) and embedded [Open Sans subsets](../assets/FONT-LICENSE.txt).
