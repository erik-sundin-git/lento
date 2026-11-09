# slowdown (working name)

An open-source practice tool for musicians that slows music down without changing its pitch. It also shifts pitch, plays A-B loops, sets markers and has a speed trainer, EQ and karaoke mode. It comes as a GUI and a CLI that share one engine. Linux first. Licensed GPL-3.0-or-later.

Status: early development. See [PLAN.md](PLAN.md).

## Development
```sh
nix develop            # toolchain + native libs (Rubber Band, ALSA/PipeWire, GPU libs)
cargo xtask check      # fmt, clippy, tests, licence and naming checks
```
