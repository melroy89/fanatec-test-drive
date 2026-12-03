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

On the combined module (`F698FA5E513CA94BDA1FE40`), the 395.77 m reference lap took 5,276 ticks. Graphical, headless, evdev and HID PID replay produced the same simulation and request hash. Each hardware backend accepted 3,520 effect batches. The 1080p run on the RX 7900 XTX recorded 16.66 ms median and 17.07 ms p95 frame time.

Separate abrupt-exit tests captured a final USB damper stop through each backend. Offline tests also cover archived #187 sign vectors and an 8-bit scaling capture. The simulator leaves precision selection to the driver.

**Still open:** physical torque direction and stock-versus-patched feel, mid-lap unplug/replug, accessory output on each device, #188 non-USB probe rejection and #189 hardware IDs on other models. The Windows comparison also leaves automatic precision selection and some zero-limit behaviour unresolved.
