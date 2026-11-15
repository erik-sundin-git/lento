# Playhead loopback check (SPEC-PLAY-012 AC1, manual)

Goal: the drawn playhead is what the listener hears now, within +-20 ms, at 50%, 100% and 150% speed, on the device you use.

Automated tests (`crates/control/tests/playhead_live.rs`) prove the estimator follows the engine within 5 ms on a manual clock. They cannot measure the real output latency; this procedure does.

## Setup
1. A click track with a sharp click every 1.000 s (the test kit's `click_track`, or a recorded metronome). Note each click's time in the song, `c_k` (seconds).
2. Connect the output to the input of a recorder with a known flat latency: a loopback cable (headphone out to line in) or a second device that hears the speaker. Record at 48 kHz or higher and keep the recording's clock zero at the moment you press play.
3. Set `playhead_offset_ms = 0` in `[gui]` of the config file.

## Measure
1. Start the recorder, then play from 0 at the chosen speed (the GUI, or `slowdown play`).
2. In the terminal player, press a key bound to "show time" or screen-record the window at 60 fps; in the GUI, screen-record the window. Both show the playhead position as a time or a line over the waveform.
3. For several clicks, find the frame where the playhead line crosses the click's position in the song (`c_k`), at screen time `s_k`, and the click's arrival in the recording at `r_k`.
4. The error for each click is `s_k - r_k` (account for the screen recorder's own delay by measuring it once with a screen that shows a timer next to the recorder's clock, and subtract it).

## Pass
- Median error and every individual error within +-20 ms at all three speeds.
- If the median is outside, enter its negative as `playhead_offset_ms` (positive = sound arrives later than drawn) and repeat once. Bluetooth headphones typically need +150 to +250 ms; that is what the manual offset (-500..+500 ms) is for, and AC1 is then checked with the offset applied.

## Record
Write the device, speeds, median and worst error, and the offset used in the PR or in `docs/milestones/M3.md` (QA table).
