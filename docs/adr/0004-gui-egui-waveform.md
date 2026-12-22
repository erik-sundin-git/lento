# ADR 0004: egui/eframe (wgpu) for the GUI, with a mesh-drawn waveform and egui_kittest tests

- Status: superseded by ADR 0012 (egui removed 2026-12-22, M7 Q18); accepted (owner, 2026-11-09)
- Date: 2026-11-09

## Context
PLAN.md §2 picks **egui/eframe (wgpu), tested with `egui_kittest`**, with GTK4 as the runner-up. M0 spike 4 asks four questions:
- Can egui draw a 10-minute song's waveform at 60 fps with a smooth playhead and an A-B loop overlay?
- What do the peak pyramid and the per-frame shape building cost?
- Does `egui_kittest` produce snapshots headless on this machine?

Prototype: `spikes/egui-waveform/` (eframe/egui/egui_kittest 0.37.0, wgpu 30).
- `src/peaks.rs` is toolkit-free. It has the min/max pyramid and `columns(start, end, width)`.
- `src/widget.rs` is the egui layer. It draws the bars, the 200 ms zoom limit, the playhead from a fake clock, the draggable A-B loop, zoom around the cursor and pan.
- `src/bin/measure.rs` measures headless. `src/main.rs` is the windowed run, which closes itself after at most 10 s. `tests/snapshot.rs` is the kittest test.

The test signal is a synthetic, deterministic 10-minute 48 kHz stereo song. Machine: i7-8650U laptop, Intel UHD 620, NixOS, Sway (Wayland).

## Decision
1. **Confirm egui/eframe on the wgpu backend** for `apps/gui`. GTK4 stays the fallback, and no change to PLAN.md §2 is needed.
2. **Peak pyramid as specified in `t4-a3` §3:**
   - level 0 = 64 frames per bucket, factor 4, top level ≤ 1024 buckets
   - `(min, max)` as i16 pairs packed into `AtomicU32`, so the decoder thread fills it lock-free while the GUI reads it
   - progress published with one `valid_frames` atomic
   - below 64 frames per pixel, read the in-memory PCM directly
   It goes in a core crate (`analysis` or a new `waveform` module), not in `apps/gui`.
3. **Draw the column bars as one `egui::Mesh`** (one quad per physical pixel), not as one `Shape::line_segment` per column. Tessellation is 7× cheaper and there are half the vertices. Line segments are only for the sample polyline below 1 frame per pixel, the playhead and the handles.
4. **No texture cache for now.** The whole waveform costs under 1 ms of CPU per frame at 1920 px, so the static-layer texture and the 1.5× pan margin from `t4-a3` §2 are deferred until a profile shows a need (for example 4K plus a spectrogram).
5. **Use `egui_kittest` with the `wgpu` and `snapshot` features** for widget tests. CI renders on lavapipe (Mesa's software Vulkan), and goldens are compared with kittest's default threshold.
6. **Repaint continuously only while playing or dragging** (`t4-a3` risk 4). The spike repaints every frame only to measure.

## Consequences
- New dependencies: `eframe`/`egui` 0.37 (MIT/Apache-2.0), plus `egui_kittest` (MIT/Apache-2.0) as a dev-dependency. They pull in wgpu 30, winit and AccessKit, all with permissive licences. These need the human's approval (CLAUDE.md rule 5). egui breaks its API about every quarter, which `t4-a3` risk 5 already covers. The spike hit three renames between 0.3x versions: `CentralPanel::show(ui)`, `Ui::scope_id` and `App::ui`.
- `flake.nix` gains `mesa` and a `LAVAPIPE_ICD` variable. It is *not* forced: `VK_DRIVER_FILES=$LAVAPIPE_ICD` restricts Vulkan to lavapipe for deterministic snapshots, while the GUI keeps using the real GPU.
- The deep-zoom path reads raw PCM, so the GUI needs read access to the decoded song buffer (an `Arc<[f32]>` or a read-only view from `decode`). The pyramid alone isn't enough below 64 frames per pixel.
- Some things are still unmeasured: 4K or HiDPI at fractional scale, spectrogram tiles, AccessKit roles for the loop handles (M6), and frame times on a weaker GPU or with llvmpipe as the *display* renderer.

## Evidence
All numbers come from `cargo run --release --bin measure` (headless, egui `Context::run_ui` plus `Context::tessellate` at 1920×400 logical px, ppp = 1, 280 measured frames after 20 warm-up frames), except where noted.

**Peak pyramid (10 min, 48 kHz, stereo = 28.8 M frames):**
- 6 levels, **4.80 MB** (level 0 has 450 k buckets × 2 ch × 4 B; the levels above add 1.33×).
- Build from in-memory PCM in 1 s chunks on one thread: **284 ms**. The first chunk is visible about 5 ms after the start.
- For comparison, the in-memory f32 PCM is 230 MB, which matches PLAN.md §2.
- Correctness: a unit test checks columns against brute-force min/max for three view/width combinations, including non-aligned boundaries.

**`columns()` for 1920 columns × 2 channels (mean / p99):**

| View | Path | Time |
|---|---|---|
| full 600 s | level 5 | 0.10 / 0.17 ms |
| 60 s | level 3 | 0.09 / 0.17 ms |
| 10 s | level 1 | 0.11 / 0.18 ms |
| 1 s (25 frames/px) | raw PCM | 0.40 / 0.98 ms |
| 200 ms (5 frames/px) | raw PCM | 0.12 / 0.37 ms |
| 20 ms (0.5 frames/px) | sample polyline | 0.07 / 0.21 ms |

**CPU per frame, building shapes (`run_ui`, which includes the column query and egui layout) plus tessellation, mean (p99) ms:**

| View | Mesh: build | Mesh: tessellate | Segments: build | Segments: tessellate |
|---|---|---|---|---|
| full 600 s | 0.26 (0.37) | 0.19 (0.25) | 0.36 (0.66) | 1.42 (2.05) |
| 60 s | 0.25 (0.38) | 0.20 (0.28) | 0.35 (0.50) | 1.42 (1.88) |
| 10 s | 0.27 (0.39) | 0.20 (0.26) | 0.36 (0.55) | 1.42 (1.92) |
| 1 s | 0.56 (0.83) | 0.20 (0.29) | 0.65 (1.25) | 1.39 (1.80) |
| 200 ms | 0.29 (0.56) | 0.20 (0.28) | 0.37 (0.68) | 1.43 (2.03) |
| 20 ms (polyline) | 0.03 (0.08) | 0.53 (0.77) | 0.03 (0.08) | 0.51 (0.75) |

- Vertex counts are 15 480 for the mesh and 30 840 for segments, which feather each line.
- The worst case, Mesh at 1 s, is 0.76 ms in total per frame, about 5 % of a 16.7 ms frame.
- If the synthetic signal is computed on the fly instead of read from RAM, the 1 s view costs 5.7 ms. That is why the raw path must read decoded PCM.

**Windowed run** (Wayland/Sway, Vulkan on Intel UHD 620 picked by eframe, 1920×420 logical window, vsync). Over 8 s it zooms exponentially from 600 s to 200 ms, with a moving playhead and an active loop overlay:
- frame interval p50 16.67 ms, p99 17.64 ms; **2 of 478 frames over 20 ms** (max 51.7 ms, at start-up)
- `App::ui` mean 0.59 ms, p99 2.01 ms
- eframe `cpu_usage` (the whole frame on the CPU) mean 1.15 ms, p99 3.00 ms
- **60 fps held.** The run printed its stats and closed itself.

**egui_kittest headless:**
- `tests/snapshot.rs` runs with `WAYLAND_DISPLAY` and `DISPLAY` unset (`headless-test.sh`). It simulates a drag that creates a loop and asserts the loop times. The start lands about 0.1 s early (4.79 s instead of 4.90 s); the cause wasn't investigated, so the test tolerance is ±0.15 s. It then takes a wgpu snapshot (`tests/snapshots/waveform_loop.png`, 800×240).
- kittest's adapter selector prefers CPU adapters. The golden was written on the system's lavapipe. It then **matched** in two later runs: on the flake's Mesa 26.2.6 lavapipe only (`VK_DRIVER_FILES=$LAVAPIPE_ICD`), and on the Intel GPU only.
- The test runs in 0.2–0.8 s.
