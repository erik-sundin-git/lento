# Rubber Band spike results

Rubber Band 4.0.0, engine version (R3 instance): 3. Options: RealTime | ThreadingNever | ChannelsTogether | PitchHighConsistency (+ TransientsMixed for "R2 mixed", + WindowShort for "R3 short"). Machine: i7-8650U, 8 threads.

## Allocation check (malloc/calloc/realloc/memalign interposed in this binary)

sanity: rubberband_new (R3) made 3004 allocations (must be > 0)

| engine | schedule | allocs in first 1 s of output | allocs after 1 s (process/retrieve) | allocs in set_*() | set_*() calls |
|---|---|---|---|---|---|
| R2 crisp | const 75% | 0 | 0 | 0 | 0 |
| R2 crisp | speed steps | 4 | 0 | 8 | 9 |
| R2 crisp | pitch steps | 0 | 0 | 0 | 9 |
| R2 crisp | reset() | 0 | | | |
| R2 mixed | const 75% | 0 | 0 | 0 | 0 |
| R2 mixed | speed steps | 4 | 0 | 8 | 9 |
| R2 mixed | pitch steps | 0 | 0 | 0 | 9 |
| R2 mixed | reset() | 0 | | | |
| R3 finer | const 75% | 40091 | 0 | 0 | 0 |
| R3 finer | speed steps | 40091 | 0 | 0 | 9 |
| R3 finer | pitch steps | 40091 | 0 | 0 | 9 |
| R3 finer | reset() | 2 | | | |
| R3 short | const 75% | 14786 | 0 | 0 | 0 |
| R3 short | speed steps | 14786 | 0 | 0 | 9 |
| R3 short | pitch steps | 14786 | 0 | 0 | 9 |
| R3 short | reset() | 2 | | | |

Per-call allocations on a fresh real-time instance (75% speed, 48 kHz, 512-frame calls):

| engine | prime with start pad | call 1 | call 2 | calls 3-10 | calls 11-400 | after reset(): pad + 400 calls |
|---|---|---|---|---|---|---|
| R2 crisp | 0 | 0 | 0 | 0 | 0 | 0 |
| R2 mixed | 0 | 0 | 0 | 0 | 0 | 0 |
| R3 finer | 0 | 0 | 0 | 40091 | 0 | 0 |
| R3 short | 0 | 0 | 0 | 14786 | 0 | 0 |

## Latency probe: start delay as reported at different moments (48 kHz)

| engine | speed | before any process() | after pad processed | after 1 s of input |
|---|---|---|---|---|
| R2 crisp | 25% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 crisp | 50% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 crisp | 75% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 crisp | 100% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 crisp | 150% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 crisp | 200% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 mixed | 25% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 mixed | 50% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 mixed | 75% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 mixed | 100% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 mixed | 150% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R2 mixed | 200% | pad 1024 / delay 1024 | pad 1024 / delay 1024 | pad 1024 / delay 1024 |
| R3 finer | 25% | pad 2048 / delay 2048 | pad 2048 / delay 2048 | pad 2048 / delay 2048 |
| R3 finer | 50% | pad 2048 / delay 2048 | pad 2048 / delay 2048 | pad 2048 / delay 2048 |
| R3 finer | 75% | pad 2048 / delay 2048 | pad 2048 / delay 2048 | pad 2048 / delay 2048 |
| R3 finer | 100% | pad 2048 / delay 2048 | pad 2048 / delay 2048 | pad 2048 / delay 2048 |
| R3 finer | 150% | pad 2048 / delay 2048 | pad 2048 / delay 2048 | pad 2048 / delay 2048 |
| R3 finer | 200% | pad 2048 / delay 2048 | pad 2048 / delay 2048 | pad 2048 / delay 2048 |
| R3 short | 25% | pad 1280 / delay 1280 | pad 1280 / delay 1280 | pad 1280 / delay 1280 |
| R3 short | 50% | pad 1280 / delay 1280 | pad 1280 / delay 1280 | pad 1280 / delay 1280 |
| R3 short | 75% | pad 1280 / delay 1280 | pad 1280 / delay 1280 | pad 1280 / delay 1280 |
| R3 short | 100% | pad 1280 / delay 1280 | pad 1280 / delay 1280 | pad 1280 / delay 1280 |
| R3 short | 150% | pad 1280 / delay 1280 | pad 1280 / delay 1280 | pad 1280 / delay 1280 |
| R3 short | 200% | pad 1280 / delay 1280 | pad 1280 / delay 1280 | pad 1280 / delay 1280 |

## (b) Latency, (c) pitch, (d) duration

Latency: start pad (input frames) / start delay (output frames) as reported by the C API, then fed/dropped.
Click offset: click train (every 0.25 s from 0.5 s, 6 s), each click located by argmax in +-50 ms around
input_pos x ratio in the aligned output; mean and std dev of (found - expected). 0 = alignment recipe is exact.
Pitch: 440 Hz sine, 10 s, 48 kHz. FFT = 65536-pt FFT at the middle; ZC = mean freq from zero crossings of the
middle 80%; spread = min..max over 8192-pt windows.
Duration: 10 s mix at 44.1 kHz; frames vs round(len/speed). RT = pad + drop + final; offline = studied mode.

| engine | speed | pad | delay | delay ms @48k | click offset mean / sd (frames) | 440 Hz FFT (cents) | ZC (cents) | 8192-win spread (cents) | RT dur err (frames) | offline dur err (frames) |
|---|---|---|---|---|---|---|---|---|---|---|
| R2 crisp | 25% | 1024 | 1024 | 21.3 | +594.1 / 81.8 | -5.983 | -5.623 | -26.1..+19.7 | +2232 | +0 |
| R2 crisp | 50% | 1024 | 1024 | 21.3 | -450.2 / 36.1 | +18.011 | -11.230 | -29.3..+21.8 | +1024 | +0 |
| R2 crisp | 75% | 1024 | 1024 | 21.3 | -151.0 / 16.0 | -0.042 | -0.022 | -12.5..+10.9 | +341 | +0 |
| R2 crisp | 100% | 1024 | 1024 | 21.3 | +0.0 / 0.0 | -0.045 | +0.000 | +0.2..+0.2 | +0 | +0 |
| R2 crisp | 150% | 1024 | 1024 | 21.3 | +116.6 / 33.1 | +34.438 | +25.800 | -35.3..+35.5 | -341 | +0 |
| R2 crisp | 200% | 1024 | 1024 | 21.3 | +174.7 / 49.7 | -22.008 | -16.476 | -22.6..+11.2 | -512 | +0 |
| R2 mixed | 25% | 1024 | 1024 | 21.3 | +594.1 / 81.8 | -0.045 | +0.000 | +0.2..+0.2 | +2232 | +0 |
| R2 mixed | 50% | 1024 | 1024 | 21.3 | -450.2 / 36.1 | -0.045 | +0.000 | +0.2..+0.2 | +1024 | +0 |
| R2 mixed | 75% | 1024 | 1024 | 21.3 | -151.0 / 16.0 | -0.045 | -0.000 | +0.2..+0.2 | +341 | +0 |
| R2 mixed | 100% | 1024 | 1024 | 21.3 | +0.0 / 0.0 | -0.045 | +0.000 | +0.2..+0.2 | +0 | +0 |
| R2 mixed | 150% | 1024 | 1024 | 21.3 | +116.6 / 33.1 | -0.045 | -0.000 | +0.2..+0.2 | -341 | +0 |
| R2 mixed | 200% | 1024 | 1024 | 21.3 | +174.7 / 49.7 | -0.045 | +0.000 | +0.2..+0.2 | -512 | +0 |
| R3 finer | 25% | 2048 | 2048 | 42.7 | -960.0 / 107.3 | -0.045 | -0.000 | +0.2..+0.2 | +10080 | +0 |
| R3 finer | 50% | 2048 | 2048 | 42.7 | -268.0 / 47.0 | -0.045 | +0.000 | +0.2..+0.2 | +6258 | +0 |
| R3 finer | 75% | 2048 | 2048 | 42.7 | -64.0 / 16.0 | -0.045 | -0.000 | +0.2..+0.2 | +4640 | +0 |
| R3 finer | 100% | 2048 | 2048 | 42.7 | +0.0 / 0.0 | -0.045 | +0.000 | +0.2..+0.2 | +3928 | +0 |
| R3 finer | 150% | 2048 | 2048 | 42.7 | +0.0 / 0.0 | -0.045 | +0.000 | +0.2..+0.2 | +3352 | +0 |
| R3 finer | 200% | 2048 | 2048 | 42.7 | +5.3 / 48.1 | -0.045 | -0.000 | +0.2..+0.2 | +3097 | +0 |
| R3 short | 25% | 1280 | 1280 | 26.7 | +720.0 / 0.0 | -0.045 | +0.000 | +0.2..+0.2 | +6240 | +0 |
| R3 short | 50% | 1280 | 1280 | 26.7 | -320.0 / 80.0 | -0.045 | -0.000 | +0.2..+0.2 | +3760 | +0 |
| R3 short | 75% | 1280 | 1280 | 26.7 | -64.0 / 35.8 | -0.045 | +0.000 | +0.2..+0.2 | +2080 | +0 |
| R3 short | 100% | 1280 | 1280 | 26.7 | +0.0 / 0.0 | -0.045 | +0.000 | +0.2..+0.2 | +1624 | +0 |
| R3 short | 150% | 1280 | 1280 | 26.7 | -135.1 / 63.8 | -0.045 | +0.000 | +0.1..+0.2 | +1619 | +0 |
| R3 short | 200% | 1280 | 1280 | 26.7 | -152.0 / 130.3 | -0.045 | +0.000 | +0.1..+0.2 | +1651 | +0 |

Pitch shift while stretched (48 kHz, 440 Hz in):

| engine | speed | shift | expected Hz | measured err (cents) |
|---|---|---|---|---|
| R2 crisp | 75% | +3 st | 523.25 | +0.027 |
| R2 crisp | 50% | -5 st | 329.63 | -7.532 |
| R2 crisp | 100% | +12 st | 880.00 | -18.423 |
| R2 crisp | 25% | +1 st | 466.16 | -2.320 |
| R2 mixed | 75% | +3 st | 523.25 | +0.027 |
| R2 mixed | 50% | -5 st | 329.63 | +0.016 |
| R2 mixed | 100% | +12 st | 880.00 | +0.002 |
| R2 mixed | 25% | +1 st | 466.16 | +0.013 |
| R3 finer | 75% | +3 st | 523.25 | +0.027 |
| R3 finer | 50% | -5 st | 329.63 | +0.016 |
| R3 finer | 100% | +12 st | 880.00 | +0.002 |
| R3 finer | 25% | +1 st | 466.16 | +0.013 |
| R3 short | 75% | +3 st | 523.25 | +0.027 |
| R3 short | 50% | -5 st | 329.63 | +0.016 |
| R3 short | 100% | +12 st | 880.00 | +0.002 |
| R3 short | 25% | +1 st | 466.16 | +0.013 |

## (e) Parameter changes mid-stream (48 kHz, 0.5-amplitude 440 Hz sine, 12 s)

Schedules (polled before every process() call, i.e. every <=512 input frames):
- const 50%: baseline, no changes
- steps: speed jumps every 1 s of input: 100,50,75,25,150,200,100,50,75,25,150,200 %
- ramp: speed sweeps 100%->25% (2..6 s) and back (6..10 s), updated per block (slider drag)
- pitch steps: speed 75%, pitch jumps every 1 s: 0,+2,-3,+7,0,-12,... st

rms min/max = 10 ms windowed RMS / ideal (1.0 = perfect); d2 = max |2nd difference| / ideal sine's (clicks >> 1);
pitch = 8192-pt FFT windows, relative to the expected pitch of each window (steps excluded: shown for const/ramp only).

| engine | schedule | changes | rms min | rms max | d2 ratio | pitch min..max (cents) | out frames vs expected |
|---|---|---|---|---|---|---|---|
| R2 crisp | const 50% | 0 | 0.364 | 1.015 | 1.02 | -29.3..+21.8 | +1024 |
| R2 crisp | steps | 11 | 0.341 | 1.042 | 1.05 | n/a | -2145 |
| R2 crisp | ramp | 2784 | 0.373 | 1.037 | 1.04 | -28.5..+29.8 | +747 |
| R2 crisp | pitch steps | 11 | 0.169 | 1.096 | 2.34 | n/a | +341 |
| R2 mixed | const 50% | 0 | 0.839 | 0.936 | 0.95 | +0.2..+0.2 | +1024 |
| R2 mixed | steps | 11 | 0.399 | 1.044 | 1.05 | n/a | -2145 |
| R2 mixed | ramp | 2784 | 0.548 | 1.051 | 1.06 | -11.2..+19.8 | +747 |
| R2 mixed | pitch steps | 11 | 0.076 | 1.017 | 1.99 | n/a | +341 |
| R3 finer | const 50% | 0 | 0.991 | 1.011 | 1.00 | +0.2..+0.2 | +6186 |
| R3 finer | steps | 11 | 0.837 | 1.136 | 1.15 | n/a | +1134 |
| R3 finer | ramp | 751 | 0.617 | 1.035 | 1.05 | -16.9..+0.2 | +4020 |
| R3 finer | pitch steps | 11 | 0.941 | 1.036 | 2.34 | n/a | +8902 |
| R3 short | const 50% | 0 | 0.987 | 1.011 | 1.01 | +0.2..+0.2 | +3200 |
| R3 short | steps | 11 | 0.843 | 1.098 | 1.13 | n/a | -123 |
| R3 short | ramp | 750 | 0.896 | 1.034 | 1.07 | -1.6..+6.7 | +1834 |
| R3 short | pitch steps | 11 | 0.893 | 1.080 | 2.50 | n/a | +4691 |

## (a) CPU: thread CPU time per second of output, 10 s stereo mix, 512-frame blocks

| engine | rate | speed | CPU s / out s | x real time | block p99 ms | block max ms | block budget ms |
|---|---|---|---|---|---|---|---|
| R2 crisp | 44100 | 25% | 0.0571 | 17x | 1.31 | 5.28 | 11.61 |
| R2 crisp | 44100 | 50% | 0.0861 | 12x | 3.93 | 6.25 | 11.61 |
| R2 crisp | 44100 | 75% | 0.0837 | 12x | 2.24 | 3.25 | 11.61 |
| R2 crisp | 44100 | 100% | 0.0358 | 28x | 0.68 | 1.59 | 11.61 |
| R2 crisp | 44100 | 150% | 0.0579 | 17x | 1.37 | 3.27 | 11.61 |
| R2 crisp | 44100 | 200% | 0.1076 | 9x | 2.55 | 4.27 | 11.61 |
| R2 crisp | 48000 | 25% | 0.0918 | 11x | 1.90 | 12.50 | 10.67 |
| R2 crisp | 48000 | 50% | 0.0998 | 10x | 2.48 | 7.22 | 10.67 |
| R2 crisp | 48000 | 75% | 0.0905 | 11x | 1.27 | 4.98 | 10.67 |
| R2 crisp | 48000 | 100% | 0.0674 | 15x | 3.28 | 4.84 | 10.67 |
| R2 crisp | 48000 | 150% | 0.1049 | 10x | 5.51 | 7.30 | 10.67 |
| R2 crisp | 48000 | 200% | 0.1187 | 8x | 2.57 | 5.81 | 10.67 |
| R2 mixed | 44100 | 25% | 0.0504 | 20x | 0.87 | 5.29 | 11.61 |
| R2 mixed | 44100 | 50% | 0.0547 | 18x | 0.97 | 5.28 | 11.61 |
| R2 mixed | 44100 | 75% | 0.0931 | 11x | 2.11 | 4.54 | 11.61 |
| R2 mixed | 44100 | 100% | 0.0614 | 16x | 1.23 | 3.89 | 11.61 |
| R2 mixed | 44100 | 150% | 0.1041 | 10x | 3.65 | 6.75 | 11.61 |
| R2 mixed | 44100 | 200% | 0.1188 | 8x | 4.92 | 6.61 | 11.61 |
| R2 mixed | 48000 | 25% | 0.0584 | 17x | 1.06 | 6.37 | 10.67 |
| R2 mixed | 48000 | 50% | 0.0567 | 18x | 0.85 | 3.93 | 10.67 |
| R2 mixed | 48000 | 75% | 0.0597 | 17x | 0.94 | 3.23 | 10.67 |
| R2 mixed | 48000 | 100% | 0.0363 | 28x | 0.61 | 1.88 | 10.67 |
| R2 mixed | 48000 | 150% | 0.0614 | 16x | 1.08 | 1.82 | 10.67 |
| R2 mixed | 48000 | 200% | 0.0730 | 14x | 1.21 | 1.76 | 10.67 |
| R3 finer | 44100 | 25% | 0.0496 | 20x | 2.58 | 21.78 | 11.61 |
| R3 finer | 44100 | 50% | 0.0712 | 14x | 2.21 | 19.01 | 11.61 |
| R3 finer | 44100 | 75% | 0.0842 | 12x | 1.97 | 16.53 | 11.61 |
| R3 finer | 44100 | 100% | 0.0784 | 13x | 1.31 | 12.95 | 11.61 |
| R3 finer | 44100 | 150% | 0.1099 | 9x | 2.56 | 13.83 | 11.61 |
| R3 finer | 44100 | 200% | 0.1370 | 7x | 2.66 | 21.88 | 11.61 |
| R3 finer | 48000 | 25% | 0.0534 | 19x | 2.70 | 21.06 | 10.67 |
| R3 finer | 48000 | 50% | 0.0765 | 13x | 2.34 | 17.69 | 10.67 |
| R3 finer | 48000 | 75% | 0.0895 | 11x | 1.83 | 15.88 | 10.67 |
| R3 finer | 48000 | 100% | 0.0856 | 12x | 1.46 | 13.35 | 10.67 |
| R3 finer | 48000 | 150% | 0.1345 | 7x | 2.76 | 17.25 | 10.67 |
| R3 finer | 48000 | 200% | 0.2028 | 5x | 4.84 | 21.95 | 10.67 |
| R3 short | 44100 | 25% | 0.0299 | 33x | 1.76 | 8.71 | 11.61 |
| R3 short | 44100 | 50% | 0.0294 | 34x | 0.92 | 5.06 | 11.61 |
| R3 short | 44100 | 75% | 0.0335 | 30x | 0.81 | 3.89 | 11.61 |
| R3 short | 44100 | 100% | 0.0313 | 32x | 0.43 | 3.73 | 11.61 |
| R3 short | 44100 | 150% | 0.0427 | 23x | 0.97 | 3.85 | 11.61 |
| R3 short | 44100 | 200% | 0.0478 | 21x | 0.99 | 3.97 | 11.61 |
| R3 short | 48000 | 25% | 0.0350 | 29x | 2.11 | 9.19 | 10.67 |
| R3 short | 48000 | 50% | 0.0336 | 30x | 1.20 | 4.68 | 10.67 |
| R3 short | 48000 | 75% | 0.0458 | 22x | 1.40 | 6.26 | 10.67 |
| R3 short | 48000 | 100% | 0.0603 | 17x | 0.95 | 6.51 | 10.67 |
| R3 short | 48000 | 150% | 0.0536 | 19x | 1.17 | 4.90 | 10.67 |
| R3 short | 48000 | 200% | 0.0589 | 17x | 1.19 | 5.72 | 10.67 |
