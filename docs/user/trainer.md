<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# The speed trainer

The trainer raises the speed of a loop a little after each pass, so you can practise a hard
passage slowly and work up to full tempo.

## Use it
1. Set a loop ([loops and markers](loops-and-markers.md)). The trainer needs a loop.
2. Open the trainer: `Ctrl+D` opens the drawer; choose the **Trainer** tab. `Ctrl+T` shows or
   hides the trainer strip under the waveform.
3. Set **Start** (percent speed), **Target**, **Step** (percentage points) and **Every** (passes
   per step).
4. Press **Start trainer**, or `T`. Press `T` again to stop. **Reset trainer** goes back to the
   start speed.

Example: start 60 %, target 100 %, step 5, every 2 passes: the loop plays twice at 60 %, twice
at 65 %, and so on.

## Options
- **At the target:** *Keep looping* (stay at the target speed), *Stop* (stop the trainer, keep
  the speed) or *Ramp again* (drop back to the start speed and ramp again).
- **Manual gate:** the speed steps only after you confirm a clean pass with `Ctrl+Enter`.
- **Resume from saved speed:** start from the speed saved with the loop.
- **Chime at target:** play a sound when the target is reached.

The drawer shows how far the ramp is and the loop's personal best (the highest speed reached).

## Terminal
- `lento play --loop @name --trainer --trainer-start 60 --trainer-target 100 --trainer-step 5 --trainer-every 2`
- In the player, `Shift+T` starts and stops it, and `t` opens a prompt for
  `START TARGET STEP EVERY`.
- `lento render ... --loop ... --trainer` renders the ramp to a file; see [export](export.md).

Limits: step 0.1 to 50 points, every 1 to 99 passes.
