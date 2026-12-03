# Driver testing guide

Use the same simulator build, recording and wheel tuning when comparing driver revisions. The default `trace` backend works offline. An evdev or HID PID session requires `--backend`, a writable `--device` and `--arm-hardware`.

## Select a scenario

Run `./fanatec-test-drive-headless run --headless --scenario regression-suite --out suite` for the offline effect sweep. Add `--ticks N` to bound a scripted run.

| Scenario | What it exercises |
| --- | --- |
| `lap` | Steering alignment, road vibration, damper, inertia and friction. Cobbles use 0.22 m spacing and kerbs 0.65 m. Contact count sets vibration strength |
| `regression-suite` | Constant force, four condition effects and five periodic waveforms. The tested HID PID path supports sine and skips the other four periodic waveforms in this suite |
| `stationary` | One effect at rest. Select its PID type with `--solo` |
| `mix` | Two concurrent damper effects |
| `condition-gain` | Fixed coefficient, changing per-effect gain on damper, inertia and friction. Use HID PID to exercise driver PR #196 |
| `coefficient-scaling` | Coefficients 0, 1638, 3277 and 8192 on the three resistance effects for PR #197 |
| `lifecycle` | Start with two repeats, update while active, stop and reuse the effect slot with three repeats |
| `spring-gain` | Both condition blocks, asymmetric coefficients and gains of 0, 50, 50, 100, 50 and 0 percent |
| `signed-boundaries` | Independent signed X/Y pairs around quantisation transitions and at both signed endpoints for damper, inertia and friction. Real output requires `--signed-hardware` |
| `signs` | Independent coefficient signs on spring, damper, inertia and friction. Physical playback also requires `--signed-hardware` |

For `--solo`, use 1 for constant, 3–7 for square, sine, triangle, saw up and saw down, or 8–11 for spring, damper, inertia and friction.

## Select the wheel interface

**Evdev** uses the wheel’s force-feedback event node. **HID PID** uses the CSL DD’s hidraw node (USB ID `0eb7:0020`) bound to the Fanatec driver. A HID PID session resets the driver's effect table at startup. Close other force-feedback applications first. To identify candidate hidraw nodes after connecting the wheel:

```sh
for node in /sys/class/hidraw/hidraw*; do
  if grep -qx 'HID_ID=0003:00000EB7:00000020' "$node/device/uevent"; then
    echo "/dev/${node##*/}"
  fi
done
```

The simulator checks the driver binding and expected PID report IDs when opening the selected node. Effects have a 200 ms replay length. Window focus loss disarms interactive force output. A missed send deadline stops a hardware run. Game gain scales the requests. Actual torque also depends on the wheelbase and its tuning.

Use `garage "$wheel"` with the graphical or headless binary to inspect firmware, rim, axes, tuning and exposed outputs. Optional `--rpm-leds` and `--gear-display` use the input device selected by `--wheel`. On normal exit the session restores saved LED brightness and clears the display. The separate `tune "$wheel" NAME VALUE` command writes one supported wheelbase setting and checks its readback.

## Verify USB output

`compare` checks the simulation and effect-request hash, tick count, lap timing and completion status. For observed wheel commands, capture a gain or scaling run with Linux usbmon. Identify the wheel’s current bus with `lsusb -d 0eb7:0020`; use its decimal bus number for the monitor filename. Set `pid_device` to the hidraw path found above. This example assumes bus 7 and both PRs in 4-bit mode.

```sh
bus=7
pid_device=/dev/hidraw2
sudo cat "/sys/kernel/debug/usb/usbmon/${bus}u" | ./fanatec-test-drive-headless run --headless \
  --scenario condition-gain --backend hid-pid --device "$pid_device" --arm-hardware \
  --usbmon /dev/stdin --expected-usb 0,1,2,1,0 --out combined-gain
```

The output directory contains `wheel.usbmon` and `summary.json`. The verifier matches submissions to completions, checks the coefficient sequence and requires final stops for all three resistance slots. To check a saved capture while the wheel still has its recorded USB address:

```sh
./fanatec-test-drive-headless verify-usb combined-gain/wheel.usbmon \
  --device "$pid_device" --expected 0,1,2,1,0
```

## Verified on the CSL DD

The 4-bit USB captures produced the following coefficient sequences on each of damper, inertia and friction. All 96 transfers across the eight captures completed and each run showed final slot stops.

| Driver build | Condition gain | Coefficient scaling |
| --- | --- | --- |
| Stock | 1 | 0, 1, 4 |
| #196 only | 0, 1, 0 | 0, 1, 4 |
| #197 only | 2 | 0, 1, 2, 4 |
| Both fixes | 0, 1, 2, 1, 0 | 0, 1, 2, 4 |

On the combined module (`F698FA5E513CA94BDA1FE40`), the original 395.77 m reference lap took 5,276 ticks. Graphical, headless, evdev and HID PID replay produced the same simulation and request hash. Each hardware backend accepted 3,520 effect batches. The 1080p run on the RX 7900 XTX recorded 16.66 ms median and 17.07 ms p95 frame time.

The alpine reference lap covers 458.17 m in 5,673 ticks. Its rendered and headless simulation and effect hashes matched. A 1080p scripted drive on the same RX 7900 XTX measured 16.66 ms median and 17.15 ms p95. The hardware batch counts above apply to the original circuit. The 480 m handling run finished in 6,147 ticks, stayed within 0.81 m of the centreline and matched its headless replay.

Separate abrupt-exit tests captured a final USB damper stop through each backend. Offline tests also cover archived #187 sign vectors and an 8-bit scaling capture. The simulator leaves precision selection to the driver.

## Automated qualification

The workflow records and replays every effect scenario. The Linux uinput test runs the real evdev backend with one effect slot, captures both condition blocks, disconnects the virtual wheel during playback, opens a new session on its replacement and pauses the client to exercise the watchdog. Run it locally with a writable `/dev/uinput` and access to newly created event nodes:

```sh
cargo test --locked --no-default-features --test virtual_wheel -- --ignored --nocapture
```

`qualification/kernel/run.sh KERNEL_VERSION KERNEL_IMAGE` builds the pinned PR decision code against the matching installed headers and boots a disposable x86-64 QEMU guest. It checks #188’s non-USB guard and virtual-client ordering, #189’s 13 USB IDs and driver families, #196’s condition gain on both blocks and #197’s full signed input range at both precisions. It tests the transport decision in isolation. No wheel is passed to the guest. The fixture uses Kbuild, a static BusyBox, cpio, curl, gzip, modprobe, zstd and QEMU.

The garage can record raw USB segments while driving. These files are listed in `capture_files`; coefficient qualification still uses the dedicated CLI scenarios. Select a subset of logged signals with `--telemetry --channels steering,speed,gain`, or toggle them live. The plotter supports both partial and complete frames.

Physical torque direction, comparative driving feel and accessories on other models need operator observations. The Windows comparison leaves automatic precision selection and some zero-limit behaviour unresolved.
