![Fanatec Test Drive](docs/banner.svg)

<p align="center">A Linux time trial for Fanatec wheels and keyboards.</p>

Take on five courses, from the icy patches of Alpine to the sweeping turns of Club Oval. Record a lap, then race your ghost to see where you can gain time.

![Lap two at the Alpine Sweeper, 1.03 seconds ahead of the best lap](docs/timed-lap.jpg)

## Start driving

Run this command from the extracted Linux package.

```sh
./fanatec-test-drive play
```

Press **Enter** or click **Press Enter to Drive** on the [Alpine Club title screen](docs/title.png) to reach the [starting grid](docs/alpine-circuit.jpg). Press **G** on the title screen to open the garage first. The lap clock and wheel forces stay idle while the title is visible. Use `play --skip-title` for a direct start.

A connected Fanatec wheel starts with force feedback at 75% game gain if supported. On the keyboard, use **↑ / ↓** for throttle and brake and **← / →** to steer. Gears shift automatically until you use a bound paddle.

Press **G** for the garage, **R** to recover to the track, or **Esc** to finish. Press **~** to toggle the FPS and frame-time graphs.

## Drive with a Fanatec wheel

Open the garage and press **K** to calibrate steering, throttle and brake. Follow the prompts and press **Enter** to capture each position. Press **P** to bind your shift paddles. The game saves these settings to the active wheel profile.

On **Wheel**, check the [live pedal meters](docs/wheel-garage.jpg) and invert any pedal that reads backwards. On **Response**, lower [**Full brake at**](docs/game-response.jpg) if you want full braking with less pressure. On **Drive**, choose a course or controller and press **F6** to start.

## Choose a course

Press **G** to open the garage. On **Drive**, use **F2** to change course and **R** to choose road conditions. **F6** starts a new session with those choices. **G** resumes the existing session with its current course and conditions.

![Garage with the course map, paint colours and car preview](docs/garage.jpg)

| Course | Layout | `--track` value |
| --- | --- | --- |
| Alpine (default) | 458 m of mixed surfaces with a slalom, cobbles, kerbs and two ice patches | `circuit` |
| Handling | Left and right 32 m arcs followed by a 22 m radius hairpin | `handling` |
| Proving | Straight test lane with extended ice sections | `proving` |
| Classic | 1.73 km road circuit with linked esses, a carousel and a dry racing line | `classic` |
| Club Oval | Four sweeping turns joined by straights | `club-oval` |

To start on Club Oval directly, run `./fanatec-test-drive play --track club-oval`.

## Record a lap and race your ghost

```sh
./fanatec-test-drive play --record lap.ftd
./fanatec-test-drive play --ghost lap.ftd
```

Finish a full lap for a time comparison. Use the same course for the ghost run. To watch the bundled lap, run `./fanatec-test-drive replay reference-lap.ftd`.

Recordings and ghosts from the retired Original course require an older build.

## Controls

Losing window focus pauses a force-feedback drive. Refocusing resumes it automatically.

<details>
<summary><strong>Driving controls, cameras and telemetry</strong></summary>

| Control | Action |
| --- | --- |
| ↑ / ↓ | Apply throttle / brake with the keyboard |
| S (hold) | Brake to a stop, then reverse with automatic keyboard controls. Hold ↑ to stop and drive forward again. |
| ← / → | Steer left / right with the keyboard |
| Space (hold) | Apply the keyboard handbrake |
| Bound paddles | Shift down / up and take over from automatic shifting |
| C | Cycle chase, bonnet, cockpit and trackside cameras |
| V | Hide or restore the driving HUD. The armed force-feedback indicator stays visible |
| Backquote (grave accent) | Show or hide the performance panel |
| Tab | Show or hide the telemetry graph |
| H / D | With telemetry open, cycle the signal / switch between the last 10 seconds and 100 metres |
| G | Open the garage or return to the current drive |
| [ / ] | Decrease / increase game gain by 10 percentage points during live play |
| F | Cycle the solo force-feedback effect during live play |
| F1 | Toggle wheel forces while the game window is focused and a force-feedback backend is selected |
| R | Recover to the track centre, including while recording. With legacy physics, restart if telemetry logging is off |
| Esc | Finish the session and write the requested recording and results |
| Enter | Close the finish screen after completing an open course |
| Ctrl+C (terminal) | Interrupt the session and save requested output, including while paused after focus loss |

</details>

<details>
<summary><strong>Garage controls by page</strong></summary>

| Page | Control | Action |
| --- | --- | --- |
| Any | Tab / G | Cycle garage pages / return to the current drive |
| Drive | F2 / F3 | Cycle course / controller |
| Drive | R | Cycle dry, wet, gravel, snow and ice for the next drive with current physics |
| Drive | L or paint swatch | Change the car colour immediately and remember it for future drives |
| Any | Drag over the car / scroll / right-click | Rotate the view / zoom / reset the camera |
| Drive | F4 / F5 | Switch manual driving and autopilot / select the next binding profile |
| Drive | H | Switch between the analog RPM dial (default) and digital shift LEDs. Speed and gear stay numeric. The choice is saved. |
| Drive | S | Lower engine volume by 10 percentage points. At 0% the engine is muted. Press again for 100%. |
| Drive | O / Y | Toggle supported rev LEDs / gear display for the next drive |
| Any | F6 | Save the current drive and start the selected setup |
| Wheel | K / P | Start steering and pedal calibration / bind shift paddles. Both disarm feedback |
| Wheel | Enter | Capture the requested axis position or pressed paddle |
| Wheel | Q / W / E / M | Cycle the throttle / brake / clutch / handbrake axis |
| Wheel | F7 / F8 / I / N | Invert throttle / brake / clutch / handbrake |
| Wheel | Backspace | Reset pedal peaks |
| Response | ↑ / ↓, then ← / → | Select a setting, then decrease / increase its value |
| Response | A / B | Cycle static / dynamic damping |
| Response | Z / L | Cycle steering dead zone / steering lock |
| Response | F9 / F10 | Cycle throttle release dead zone / full-throttle point |
| Response | F11 / F12 | Cycle brake release dead zone / full-brake point |
| Response | [ / ], F | Adjust game gain or cycle the solo effect |
| Base | J, − / =, V | Select a driver setting, decrease / increase its pending value, then apply it to the wheelbase |
| Data | T / U | Toggle telemetry / USB recording |
| Data | 1–8 | Toggle steering, throttle, brake, speed, yaw, slip, force level and gain channels, respectively |
| Data | Backquote / 0 | Toggle the performance panel / switch between compact and detailed views |
| Data | 9 | Toggle performance samples in the telemetry recording |

</details>

## Wheel setup and feedback options

Use `play --keyboard` to select the keyboard, `play --wheel <event-path>` to select a wheel, or `play --backend trace` for input-only driving. Use `play --garage` to start in the garage.

<details>
<summary><strong>Wheel profiles, pedal axes and wheelbase settings</strong></summary>

The three wheel profiles start with these Linux ABS axis assignments. Confirm them on **Inputs** and calibrate the brake at your preferred maximum pressure. Pedals connected separately by USB need a separate input-device binding.

| Profile | Throttle | Brake | Clutch |
| --- | --- | --- | --- |
| 1 · CSL DD, two pedals | 2 | 5 | Unassigned |
| 2 · Three pedals | 1 | 5 | 2 |
| 3 · ClubSport DD+ GT3 with V3 pedals connected to the base | 2 | 5 | 1 |

Supported rev LEDs and gear displays default to on. Toggle each under **Drive**. **Response** saves damping, steering and pedal settings per profile. On **Base**, **Apply to wheelbase** disarms feedback, writes the pending driver setting and checks its readback.

</details>

<details>
<summary><strong>Calibrate a wheel from the terminal and test at 5% gain</strong></summary>

List the devices and substitute your wheel’s event path for the CSL DD example below.

```sh
./fanatec-test-drive devices
wheel=/dev/input/by-id/usb-Fanatec_FANATEC_Wheel-event-joystick
./fanatec-test-drive calibrate "$wheel" wheel.json
```

Close other force-feedback applications. For a low-gain test run with this calibration, use a fresh recording filename.

```sh
./fanatec-test-drive play --wheel "$wheel" --calibration wheel.json \
  --backend evdev --device "$wheel" --arm-hardware --gain 5 --record lap.ftd
```

</details>

<details>
<summary><strong>Force feedback, shift feel and throttle response</strong></summary>

Driving uses feedback revision 8 and a damper by default. Gear changes produce a short pulse when the clutch takes load.

- Adjust **Shift feel** in Garage → Response or use `--shift-feel 0–100` (0 disables it).
- Use `--rack-only` to isolate steering rack forces or `--ffb-revision 2` for the older response.
- Change the resistance effect with `--condition-mode friction` or `--condition-mode inertia`.
- Use `--periodic-texture` for a dedicated sine effect on cobbles.
- Use `--gentler-throttle` to map half pedal to 40% throttle.

See the [steering feedback measurements](qualification/physics/ffb-v3.md).

</details>

## Telemetry and run comparisons

Use `--out <directory>` for a session summary and graphical frame timings. Add `--telemetry` for per-tick data in `telemetry.jsonl`. From the garage, **Data** lets you select channels and start logging. New sessions default to `$XDG_STATE_HOME/fanatec-test-drive` (usually `~/.local/state/fanatec-test-drive`).

<details>
<summary><strong>Telemetry buffering and performance sampling</strong></summary>

Telemetry writes run in the background. The queue holds one second of samples. If it fills, the simulation waits for the writer to catch up to preserve every sample. Normal exit drains pending writes before saving the summary.

**Record performance** adds frame times, simulation timing and CPU/GPU readings to telemetry up to four times per second, even with the panel hidden. Hardware sensors refresh once per second. Unavailable readings are `null`.

</details>

<details>
<summary><strong>Record, replay, compare and plot headless runs</strong></summary>

The graphical runner targets 60 FPS with VSync. The graphical and headless runners share a 120 Hz simulation. To compare two runs, use fresh output directories. Omit `--distance` for a time-based plot.

```sh
./fanatec-test-drive-headless run --headless --out baseline --record baseline.ftd --telemetry
./fanatec-test-drive-headless replay baseline.ftd --headless --out replay
./fanatec-test-drive-headless compare baseline replay
./fanatec-test-drive-headless plot baseline distance.svg --distance
```

</details>

## Build from source

From the checkout, launch the graphical game with `cargo run --release --locked -- play`. It uses Bevy with X11 and requires a working graphics stack.

<details>
<summary><strong>Build and test the headless version</strong></summary>

```sh
cargo test --workspace --locked --no-default-features
cargo build --release --locked --no-default-features --target-dir target/headless
target/headless/release/fanatec-test-drive run --headless
```

</details>

<details>
<summary><strong>Set up optional Procar engine recordings</strong></summary>

Graphical driving and modern replays play a locally supplied Procar bank. Place the four stereo float WAVs in `$XDG_DATA_HOME/fanatec-test-drive/audio/procar/` (default `~/.local/share/fanatec-test-drive/audio/procar/`) under the names `on_low.wav`, `on_midhigh.wav`, `off_lower.wav`, and `off_midhigh.wav`. Pitch follows crankshaft RPM, including at idle and during clutch disengagement. The package ships without the recordings. [Procar sample bank](https://github.com/markeasting/engine-audio/tree/d246a85323e42621dc4c16455806ceeba03da098/public/audio/procar)

</details>

## Guides and credits

For hardware scenarios, USB capture commands and measured CSL DD results, see the [driver testing guide](COVERAGE.md). Bundled models and materials are listed in the [asset credits](assets/SOURCES.md).

The [Alpine Club design guide](docs/alpine-club/README.md) covers the colour palette, lettering, garage and driving HUD.
