# T4-A3: Waveform/Timeline Widget and GUI Technical Risks

Team 4 (GUI & CLI), agent 3. Written from domain knowledge with no live web check. Items marked (verify) need confirmation before anyone depends on them.

## 1. Requirements (what "done" means)

| Req | Target |
|---|---|
| Overview | A 10-min song shows a full-width waveform in <100 ms after peaks exist. While decoding, it fills in left to right and never blocks the UI. |
| Zoom | From the whole song (~26 M samples at 44.1 kHz) down to ~200 ms (~9k samples), with no visual jump between levels. At the deepest zoom, draw the sample polyline (and dots at extreme zoom). Zoom is centred on the cursor (wheel/pinch) and pans with drag or the scrollbar. |
| Playhead | Smooth at 60 fps (or the display rate). It shows the **audible** position: output-device latency and the time-stretcher's latency are subtracted. Error stays under ~5 ms at any speed (25-200%). Auto-scroll uses page-flip or a centred-follow mode. |
| Overlays | An A-B loop region (shaded, with two drag handles), markers (vertical lines plus labels, draggable, snap to zero-crossing/beat optional), and a selection. Hit-testing works with a few-pixel tolerance on HiDPI. |
| Spectrogram | Optional pane or overlay. It needs a log-frequency axis with piano-key or note labels, which is what transcription needs; a linear FFT view is not enough. Adjustable dB range. Rendered in the background. |
| A11y/keyboard | Arrow keys nudge the playhead and markers. Accessible names for the loop and marker handles. |

## 2. Rendering model (toolkit-independent)

The core rule: **never draw more primitives than there are pixel columns.** At any zoom the widget asks the core for `columns(view_start, view_end, width_px) -> [(min,max,rms); width_px]`. Each column then becomes one vertical line, or a filled quad strip. That is at most about 4k primitives at 4K width, and every candidate toolkit handles that even on the CPU. Below about 1 sample per pixel, switch to a polyline over the raw samples.

Layering:
1. **Static layer**: the waveform (and spectrogram) for the current view, cached as a texture or image. It is invalidated only on zoom/pan/resize or when new peaks arrive.
2. **Overlay layer**: loop shading, markers and handles. Cheap; redraw on change.
3. **Playhead layer**: one line, redrawn every frame while playing. Ideally this repaints only a dirty rect, or is a GPU quad.

Smooth panning: render the static layer roughly 1.5x wider than the viewport, and blit it at an offset during drag or auto-scroll. Re-render only when the offset leaves the margin.

### Playhead / audible-position sync (the real risk)

Wall-clock extrapolation from the "play" press drifts. The playhead has to be driven by the audio clock instead:

- In each callback, the audio thread publishes a snapshot through a seqlock or an atomic pair of u64s: `{source_pos_at_buffer_start (in source-file samples), output_frames_written, host_time_of_callback, playback_rate}`.
- **Latency terms:**
  - Device latency: cpal `OutputCallbackInfo::timestamp().playback - callback`, ALSA `snd_pcm_delay`, the PipeWire `pw_stream_get_time` delay field, or JUCE `getOutputLatencyInSamples()`.
  - Stretcher latency: Rubber Band `getLatency()`/`getStartDelay()`, or the SoundTouch equivalent. It is measured in output frames and corresponds to `latency * rate` source samples.
- **Audible source position** = `source_pos_at_buffer_start - stretcher_latency_src - device_latency_out*rate`.
- **GUI side:** at frame time `now`, compute `pos = snapshot_pos + (now - snapshot_time) * rate * sr`. Clamp it so it never runs backwards. Low-pass the correction (slew less than ~2 ms/frame) so callback jitter (period 5-20 ms) does not make the playhead stutter.
- Loops: the snapshot carries a loop generation counter so that the GUI wraps cleanly at B→A and does not draw a lerp back across the screen.
- Pitch shift changes latency without changing rate, so latency has to be read live, not cached.
- Repaint scheduling: request continuous frames only while playing. Use vsync-driven ticks (egui `request_repaint`, the JUCE `VBlankAttachment`, the GTK `add_tick_callback` frame clock, Qt `QQuickWindow::frameSwapped`/`update()`). Avoid timer-driven repaints, which beat against vsync and judder.

This logic belongs in a toolkit-agnostic core crate or class and gets unit tests with a fake clock.

## 3. Peak-data pipeline

**Decode.** A background thread decodes to PCM in memory. Ten minutes of stereo at 44.1 kHz is 211 MB as f32 and 106 MB as i16. The stretcher needs random access anyway (for loops and seeking), so keep the full PCM, as f32 or with an optional i16 mode on low-RAM machines. Symphonia (Rust) or FFmpeg/libsndfile/minimp3 (C++) decode a 10-min MP3 in roughly 0.3-1 s on a desktop.

**Multi-resolution cache (a min/max mipmap):**
- Level 0: 1 bucket = 64 samples, storing `(min,max)` as i8 or i16 pairs per channel, plus optional RMS. For 10-min stereo with i16 that is about 3.3 MB.
- Level n: bucket = 64·4ⁿ samples (factor 4), up to the level where the whole song fits in about 1k buckets. Total overhead is about 1.33x level 0.
- Column query: pick the coarsest level whose bucket is no larger than samples-per-pixel, then aggregate min/max of the buckets that fall in each column. Use exact fractional column boundaries, or the waveform "swims" while you zoom.
- Below 64 spp, read raw PCM directly. It is already in memory.

**Progressive display.** The decoder emits chunks of about 1 s. A peak worker folds each chunk into level 0 and propagates it up the levels incrementally, then bumps an atomic `peaks_valid_until` plus a generation counter. The GUI polls the counter each frame, or is woken by a channel message, and draws the decoded part, with a "decoding…" hatch for the rest. For formats with a known length (WAV, FLAC, and MP3 with a Xing/LAME header) the full timeline width is known up front, so the layout does not reflow.

**Disk cache.** Write peaks to `$XDG_CACHE_HOME/<app>/peaks/<hash(path,size,mtime)>.peaks` so a reopen shows the overview instantly, before PCM decoding finishes. A format similar to BBC `audiowaveform`'s `.dat` is fine. Tiny files, LRU-pruned.

**Spectrogram pipeline.**
- A separate worker runs an STFT (Rust `realfft`/`rustfft`, or FFTW/PFFFT/KissFFT in C++) with a 4096 window and hop sized to the zoom level.
- Bins are remapped to a log-frequency (semitone) axis, roughly 1/3 semitone resolution from A0 to C8. A CQT-style variable window is a later upgrade.
- Output is 8-bit magnitude **tiles**, e.g. 256 columns × 512 rows, uploaded as textures and cached by `(zoom level, tile index)`.
- The visible range is computed first, then outward. It is cancellable when the view changes.

## 4. Per-toolkit implementation assessment

| Toolkit | How to draw | Ease | Pitfalls / existing pieces |
|---|---|---|---|
| **JUCE (C++)** | `Component::paint` with `Graphics`, optionally an `OpenGLContext` | **Easiest out of the box** | `AudioThumbnail` + `AudioThumbnailCache` already do progressive, multi-resolution min/max peaks with disk-cacheable data. Tracktion Engine has more. Its software renderer on Linux is the default, and full-width 60 fps repaints at 4K/HiDPI are CPU-heavy, so repaint only the playhead rect or attach OpenGL. Licensing: JUCE 8 is AGPLv3/commercial, which effectively makes the app AGPL (verify the team accepts that). Weak a11y on Linux. |
| **Qt 6 / QML** | `QQuickItem` + `QSGGeometryNode` (GPU vertex strips), or `QQuickPaintedItem` (QPainter into an FBO), or `QQuickRhiItem` (6.7+) for custom shaders | Medium | **Do not use the QML `Canvas` element** (JS, slow). The scene graph is fast but verbose C++, and threading rules (render thread vs GUI thread) are a classic bug source. No stock waveform widget. Qt Widgets with QPainter is simpler and fine for this. Good a11y (AT-SPI). |
| **egui (Rust)** | `ui.painter()` shapes/meshes. `egui_wgpu::Callback` (PaintCallback) for raw wgpu (spectrogram textures, shaders). `TextureHandle` for cached layers. | **Easy** | Immediate mode suits a playhead naturally. Cost: the *whole UI* re-lays-out each frame while playing (cheap at this UI size, but watch battery and CPU on idle-looking screens). The default tessellator anti-aliases every line through feathering, which is fine for about 4k column lines; avoid per-sample paths. No mature waveform crate (verify); `egui_plot` is a plotting widget, not a DAW timeline, though usable as a reference. Drag handles via `Sense::drag` are trivial. AccessKit a11y. |
| **iced (Rust)** | `canvas::Program` with `canvas::Cache` per layer, or the `shader` widget for wgpu | Medium-easy | The layered `Cache` maps exactly onto static/overlay/playhead. A 60 fps tick needs a `window::frames()` subscription. The API churns between releases (0.12→0.13→0.14). Spectrogram textures through the `shader` widget are lower-level than egui's callback. |
| **Slint** | No arbitrary immediate drawing: only the `Path` element or an `Image` fed from a `SharedPixelBuffer` | **Hardest** | You would rasterize the waveform yourself (e.g. with tiny-skia) into a pixel buffer every time the view changes, then hand it over as an image. Workable but clunky, and the 60 fps playhead has to be a separate Rectangle overlay bound to a property. Raw GPU underlays exist (femtovg/Skia rendering notifiers) but are awkward. A great declarative UI with a weak custom-viz story. |
| **GTK4 (gtk4-rs or C)** | `GtkDrawingArea` + Cairo (CPU), or a custom widget `snapshot()` with GSK nodes (GPU, `GskPath` since 4.14), or `GtkGLArea` | Medium | Cairo full-redraws at 60 fps on 4K strain the CPU. Put the playhead in its own child widget or GSK node over a cached `GdkTexture`. `add_tick_callback` gives proper frame-clock sync. Ardour (with its own Cairo canvas) proves Cairo is viable for this. Native GNOME feel, good a11y. |

Reference implementations worth reading (algorithms only, as clean-room inspiration; the project is GPL anyway): BBC `audiowaveform` (C++, peak file format), `peaks.js`/`wavesurfer.js` (zoom and overlay UX), Audacity's `WaveClip`/`Sequence` summary levels, the Ardour canvas, and Sonic Visualiser (spectrogram with log-frequency, GPL, Qt).

## 5. Testing approach (headless Linux CI)

1. **Pure-logic unit tests (most coverage, no GUI):**
   - Peak mipmap correctness against brute-force min/max, including property tests over random view ranges and widths.
   - Column-aggregation boundary math (no swimming).
   - Pixel↔sample mapping and zoom anchoring.
   - Hit-testing of handles.
   - Audible-position estimator with a fake clock and injected jitter/latency, asserting error < 5 ms and monotonicity.
2. **Renderer golden images:** make the waveform/spectrogram rasterizer callable offscreen and compare PNGs with a tolerance, such as per-pixel delta plus a max-differing-pixels threshold. CPU rasterization (tiny-skia or Cairo) is deterministic, while GPU output on llvmpipe can vary slightly, hence the tolerance.
3. **Widget snapshot and interaction tests, per toolkit:**
   - egui: **`egui_kittest`** gives headless harness, simulated input, AccessKit-based queries and wgpu snapshot PNGs.
   - iced: `iced_test` (0.14, verify maturity).
   - Slint: the testing backend (`i-slint-backend-testing`).
   - Qt: QtTest + `QQuickItem::grabToImage`/`QWidget::grab` with `QT_QPA_PLATFORM=offscreen`.
   - JUCE: `Component::createComponentSnapshot` + `UnitTest`.
   - GTK4: `xvfb-run` or `GDK_BACKEND=wayland` on headless `weston`/`cage`, plus `gtk_widget_snapshot`-to-texture.
4. **CI:** a container with Mesa llvmpipe/lavapipe (`WGPU_BACKEND=vulkan`, or the GL fallback) so GPU paths run without a GPU. Store goldens in the repo, upload diffs as artifacts on failure, and regenerate through an explicit `UPDATE_SNAPSHOTS=1`.
5. **Performance regression test:** a 10-min synthetic file. Assert time-to-first-overview, column query time under 1 ms at 4K width, and frame time under 8 ms while playing, measured in the headless harness.
6. **Latency-sync manual and semi-automated check:** play a click track and loop back through a virtual sink (PipeWire null-sink plus monitor capture) to measure real playhead-vs-audio offset. Run this nightly, not per-PR.

## 6. GUI technical risks (ranked)

1. **Playhead sync across backends:** latency reporting is inconsistent across ALSA, PipeWire, Pulse and JACK. Mitigation: the core estimator above plus a user "visual offset" calibration slider (a small number of ms).
2. **Memory for full PCM** on very long files (a 1-h file is about 1.2 GB as f32). Mitigation: the i16 store, or chunked mmap'd decode cache for very long files.
3. **HiDPI and fractional scaling on Wayland:** blurry cached layers if they are rendered at logical rather than physical pixels. Always size textures in physical pixels.
4. **Idle CPU:** continuous repaint loops left running when paused, which is especially easy to do in egui and iced. Gate them on the playing state.
5. **Toolkit churn** (iced, Slint, egui all break APIs). Mitigation: isolate the widget behind the core `columns()`/`playhead()` API so the drawing code is a thin layer (~1-2k LOC).
6. **Spectrogram GPU texture limits** (max ~8k-16k px). Tiling solves it; do not use one giant texture.

## 7. Recommendation for the stack decision

**For this widget, pick Rust + egui (eframe on the wgpu backend), with egui_kittest for tests.**

Why:
- Custom painting is first-class and simple.
- Immediate mode makes the 60 fps playhead and drag handles nearly free to write.
- `egui_wgpu::Callback` gives a clean path to GPU spectrogram tiles.
- egui_kittest gives the best headless snapshot and interaction testing of any candidate.
- It shares one language with a Rust DSP core (Rubber Band via FFI, or a pure-Rust stretcher) and CLI, so the peak and estimator code is shared with no FFI.

The trade-offs to accept: a less native look, and per-frame layout cost while playing.

**Runner-up: iced**, for its layered `canvas::Cache`, if the team prefers retained/Elm architecture.

**On C++:** JUCE is the fastest path for this specific widget, because `AudioThumbnail` does the peak pipeline. Pick it only if the team also wants JUCE's audio stack and accepts AGPL.

**Avoid Slint** for an app whose centrepiece is a custom-drawn timeline. **GTK4 is viable** but more work for the GPU path, with no advantage over egui on this component.

Whatever wins, build the peak mipmap, the column query and the audible-position estimator as a toolkit-free core library. That keeps the waveform widget a replaceable ~1-2k-line skin.
