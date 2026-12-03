# Fanatec Test Drive

A native Linux time trial and force-feedback test bench. Drive a mixed-surface circuit, record your inputs and replay the same lap against another driver build. The graphical game and headless runner share a 120 Hz simulation.

![Alpine circuit at the starting grid](docs/alpine-circuit.jpg)

## Start driving

From the extracted Linux package, run:

```sh
./fanatec-test-drive play
```

Use **↑ / ↓** for throttle and brake, **← / →** to steer and **Esc** to finish. The default `trace` backend lets you drive without a wheel. To watch the packaged reference lap, run `./fanatec-test-drive replay reference-lap.ftd`.

The 458 m alpine circuit links sweeping bends, a slalom, cobblestones and kerbs. A short full-width ice patch and a separate right-side braking strip each return to dry asphalt. The lower-left map shows the next bend. Three, two and one stripe boards mark the approach to the braking sector. For a single straight pass with longer ice sections, use `play --track proving`. Use `play --track handling` for constant-radius left and right arcs (32 m), a 180° hairpin (22 m) and a separate asphalt return straight. Brake markers count down to the hairpin. At the end of either open course, press Enter or Esc on the finish screen to save and close. Older recordings automatically use the original layout. To drive against an original-layout ghost, add `--track classic`.

## Drive with a Fanatec wheel

List the connected Fanatec devices, select the wheel’s event path and follow the calibration prompts. The path below is the CSL DD used for testing.

```sh
./fanatec-test-drive devices
wheel=/dev/input/by-id/usb-Fanatec_FANATEC_Wheel-event-joystick
./fanatec-test-drive calibrate "$wheel" wheel.json
```

Close other force-feedback applications. This command uses the wheel and pedals for input, enables native Linux force feedback at 50% game gain and records your drive. Use a fresh recording filename for each lap you want to keep.

```sh
./fanatec-test-drive play --wheel "$wheel" --calibration wheel.json \
  --backend evdev --device "$wheel" --arm-hardware --gain 50 --record lap.ftd
```

Add `--ghost reference-lap.ftd` to race the packaged ghost. After finishing a recorded lap, you can use your own `.ftd` as the ghost. The HUD shows your time difference at the same track position once a complete reference lap is available. Gearing is automatic until you shift with a bound paddle.

| Control | Action |
| --- | --- |
| C | Switch chase and bonnet cameras |
| Tab | Show telemetry. H selects a signal and D switches between the last 10 seconds and 100 metres |
| G | Open the garage. With a wheel in manual play, K calibrates axes and P binds paddles for this session. Both disarm forces |
| [ / ] or F | Adjust game gain or cycle the solo effect during live play |
| Enter | Resume force feedback after switching away from the game |
| Space | Disarm wheel forces for the rest of the session |
| R | Restart a live run before a telemetry file has been opened |
| Esc | Finish and write the requested recording and results |

## Record and compare

Use a fresh output directory for each run. These commands drive a scripted lap without a display or wheel, replay its inputs and compare the simulation and requested effects.

```sh
./fanatec-test-drive-headless run --headless --out baseline --record baseline.ftd --telemetry
./fanatec-test-drive-headless replay baseline.ftd --headless --out replay
./fanatec-test-drive-headless compare baseline replay
./fanatec-test-drive-headless plot baseline distance.svg --distance
```

`--record` saves inputs for replay. `--out` writes `summary.json` and, in graphical sessions, frame timings. Add `--telemetry` with `--out` to write per-tick `telemetry.jsonl`. In the garage, **T** starts, pauses or resumes logging when an output directory is selected. Garage keys **1–8** toggle individual log channels. **U** starts or stops a wheel-filtered USB capture when you select a wheel and an output directory. The monitor must be readable by the game. Use `--monitor-source PATH` for an existing authorized reader. Omit `--distance` from `plot` for a time graph.

## Build from source

From the checkout, launch the graphical game with `cargo run --release --locked -- play`. It uses Bevy with X11 and requires a working graphics stack. To build and test the display-free version:

```sh
cargo test --workspace --locked --no-default-features
cargo build --release --locked --no-default-features --target-dir target/headless
target/headless/release/fanatec-test-drive run --headless
```

For hardware scenarios, USB capture commands and measured CSL DD results, see the [driver testing guide](COVERAGE.md). Bundled models and materials are listed in the [asset credits](assets/SOURCES.md).
