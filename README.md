# Fanatec Test Drive

A native Linux time trial and force-feedback test bench. Drive a mixed-surface circuit, record your inputs and replay the same lap against another driver build. The graphical game and headless runner share a 120 Hz simulation.

![Alpine circuit at the starting grid](docs/alpine-circuit.jpg)

## Start driving

From the extracted Linux package, run:

```sh
./fanatec-test-drive play
```

Manual driving selects a connected Fanatec wheel and enables force feedback at 75% game gain when the wheel supports it. With no wheel connected, it starts on the keyboard. Use `play --keyboard` to choose the keyboard explicitly, or `play --wheel <event-path>` to choose a particular wheel. For wheel input alone, use `play --backend trace` or select the input-only wheel in the garage.

With force feedback enabled, losing window focus pauses an active drive and its feedback. Refocusing the game resumes both.

Press **G** for the garage, or launch directly into it with `play --garage`. Use **Drive** for session setup, **Wheel** for bindings, **Response** for the game’s steering dead zone (degrees either side of centre), total steering lock and static or speed-dependent damping, and **Data** for telemetry. On **Response**, click a range to set its value, or use ↑ / ↓ to select and ← / → to adjust. The control guide explains the selected setting. Response settings are saved per wheel profile. **Base** reads the connected driver’s tuning settings. Select a setting, adjust the pending value and click **Apply to wheelbase** to disarm feedback, write it and check the readback. FF is a percentage of the wheelbase’s available force. The driver does not report calibrated torque in Nm. **Tab** cycles these pages. **F2** cycles courses, **F3** cycles keyboard and detected wheels (with or without force feedback), **F4** switches manual driving and autopilot, and **F5** selects one of three binding profiles per wheel model. Supported rev LEDs and the gear display default to **On** for graphical driving. Switch either off independently under **Drive**. **F6** saves the current drive and starts your selection.

Use **↑ / ↓** for throttle and brake, **← / →** to steer and **Esc** to finish. To watch the packaged reference lap, run `./fanatec-test-drive replay reference-lap.ftd`.

The 458 m alpine circuit links sweeping bends, a slalom, cobblestones and kerbs. A short full-width ice patch and a separate right-side braking strip each return to dry asphalt. The lower-left map shows the next bend. Three, two and one stripe boards mark the approach to the braking sector. For a single straight pass with longer ice sections, use `play --track proving`. Use `play --track handling` for constant-radius left and right arcs (32 m), a 180° hairpin (22 m) and a separate asphalt return straight. Brake markers count down to the hairpin. At the end of either open course, press Enter or Esc on the finish screen to save and close.

Use `play --track classic` for the 1.73 km road circuit. The pit straight leads into a fast north sweeper, then the ridge esses change direction before the carousel. The return leg links a valley left to a tighter double apex. A 9 m ice strip sits at the left edge of the pit straight. The racing line stays dry. Older recordings automatically use their original layout. The four-turn oval is available as `--track club-oval`. Use `--track original` to drive against a first-generation circuit ghost.

## Drive with a Fanatec wheel

![Garage wheel setup with live pedal meters](docs/wheel-garage.jpg)

For in-game setup, choose your wheel and Manual in the garage, press **F6**, then reopen the garage. Press **K** and follow the steering, throttle and brake prompts. Profile 1 (CSL DD · Two pedals) uses ABS 2 for the throttle and ABS 5 for the brake. Both default to high when released, with the clutch unassigned. Profile 2 starts with throttle ABS 1, brake ABS 5 and clutch ABS 2. Profile 3 is a starting layout for the ClubSport DD+ GT3 bundle with V3 pedals connected to the base: throttle ABS 2, brake ABS 5 and clutch ABS 1. Confirm the three axes individually in **Inputs** and calibrate the load-cell brake at your preferred maximum pressure. The game reads these pedals through the selected wheel event device; separately connected USB pedals need a separate input-device binding. On the **Wheel** page, click an axis row to cycle through available inputs. The clutch and handbrake rows also offer **Unassigned**. The Wheel page shows game output, pedal peaks and calibrated throttle/brake input before dead zones. Use **Reset pedal peaks** to start a new measurement. The feedback status shows what happens on returning to drive. In **Drive**, rev LEDs and gear display are independent options for the next drive when the selected device exposes them. On **Wheel**, click **Invert throttle** or **Invert brake** to reverse that pedal and save the change to the active profile. On **Response**, set the release dead zone and full-press point independently for each pedal. Lower **Full brake at** to reach maximum braking with less pressure. Press **P** to bind downshift and upshift. Both procedures disarm force output. Press **F6** with the wheel’s FFB option selected to drive. The game saves bindings under the active profile in your user configuration directory.

For command-line setup, list the devices, select the wheel’s event path and follow the calibration prompts. The path below is the CSL DD used for testing.

```sh
./fanatec-test-drive devices
wheel=/dev/input/by-id/usb-Fanatec_FANATEC_Wheel-event-joystick
./fanatec-test-drive calibrate "$wheel" wheel.json
```

Close other force-feedback applications. This command uses the wheel and pedals for input, enables native Linux force feedback at 5% game gain and records your drive. Use a fresh recording filename for each lap you want to keep.

```sh
./fanatec-test-drive play --wheel "$wheel" --calibration wheel.json \
  --backend evdev --device "$wheel" --arm-hardware --gain 5 --record lap.ftd
```

Current-physics evdev laps use front-tyre steering torque and contact-driven road detail. Begin qualification at **5%** game gain with Profile 1. Check restoring direction in both turns, hold a steady corner, then compare smooth asphalt, cobbles and a single kerb. For a matched comparison, add `--periodic-texture` to move cobbles to a dedicated sine slot; the game falls back to the mixed constant force if that slot is unavailable. Use `--telemetry --out <directory> --record <file>` for a reproducible drive. Full telemetry includes the mixer channels and the evdev worker’s most recent delivery. The summary records mixer settings and loaded module identity. Kernel acceptance and USB reports do not measure physical wheel torque.

Driving defaults to 75% game gain and feedback revision 5. It uses the revision 2 steering curve with 6% lighter baseline weight, tyre scrub and extra centring while trail braking. Centring eases as the front tyres slide. Use `--rack-only` to isolate the rack or `--ffb-revision 2` for the older response. The default condition is damper alone. Enable medium friction with `--condition-mode friction` (5.25% full-scale cap at 35% gain), or select inertia with `--condition-mode inertia`. The optional `--gentler-throttle` maps half pedal to 40% throttle and full pedal to 100%. [Steering feedback measurements](qualification/physics/ffb-v3.md)

Add `--ghost reference-lap.ftd` to race the packaged ghost. After finishing a recorded lap, you can use your own `.ftd` as the ghost. The HUD shows your time difference at the same track position once a complete reference lap is available. Gearing is automatic until you shift with a bound paddle.

| Control | Action |
| --- | --- |
| C | Switch chase and bonnet cameras |
| Backquote (grave accent) | Show or hide the performance panel |
| Tab | Show telemetry. H selects a signal and D switches between the last 10 seconds and 100 metres |
| G | Open the garage. With a wheel in manual play, K calibrates axes and P binds paddles in the active profile. Both disarm forces |
| [ / ] or F | Adjust game gain or cycle the solo effect during live play |
| Enter | Resume force feedback after switching away from the game |
| Space (hold) | Apply the handbrake when driving with the keyboard |
| F1 | Toggle wheel forces while driving with force feedback selected |
| R | Recover to the track centre at your current position, including while recording. Legacy physics restarts an unlogged run. |
| Esc | Finish and write the requested recording and results |

## Record and compare

Use a fresh output directory for each run. These commands drive a scripted lap without a display or wheel, replay its inputs and compare the simulation and requested effects.

```sh
./fanatec-test-drive-headless run --headless --out baseline --record baseline.ftd --telemetry
./fanatec-test-drive-headless replay baseline.ftd --headless --out replay
./fanatec-test-drive-headless compare baseline replay
./fanatec-test-drive-headless plot baseline distance.svg --distance
```

`--record` saves inputs for replay. `--out` writes `summary.json` and, in graphical sessions, frame timings. Add `--telemetry` with `--out` to write per-tick `telemetry.jsonl`. In the garage, **T** starts, pauses or resumes logging and creates a session folder under `$XDG_STATE_HOME/fanatec-test-drive` (normally `~/.local/state/fanatec-test-drive`) if needed. Garage keys **1–8** toggle individual log channels. **U** starts or stops a wheel-filtered USB capture when you select a wheel. The monitor must be readable by the game. Use `--monitor-source PATH` for an existing authorized reader. Omit `--distance` from `plot` for a time graph.

In **Garage → Data**, choose whether to show the performance panel and select compact or detailed readings. **Record performance** adds a `performance` object to the next driving telemetry row up to four times per second, even with the panel hidden. Samples include the simulation tick, frame interval, p99 and frames over 25 ms in the last 240 frames, maximum drive-step time accumulated per frame and maximum step count since the previous sample, CPU/GPU usage, RAM/VRAM and temperatures. Hardware sensors refresh once per second. Unavailable readings are `null`.

## Build from source

From the checkout, launch the graphical game with `cargo run --release --locked -- play`. It uses Bevy with X11 and requires a working graphics stack. To build and test the display-free version:

```sh
cargo test --workspace --locked --no-default-features
cargo build --release --locked --no-default-features --target-dir target/headless
target/headless/release/fanatec-test-drive run --headless
```

For hardware scenarios, USB capture commands and measured CSL DD results, see the [driver testing guide](COVERAGE.md). Bundled models and materials are listed in the [asset credits](assets/SOURCES.md).
