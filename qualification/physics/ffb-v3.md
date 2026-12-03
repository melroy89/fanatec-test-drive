# Steering feedback revision 3

The Alpine circuit trace ran for 12,000 ticks at 120 Hz and completed two laps. Replaying the same inputs produced identical serialized vehicle states at every tick in revisions 2 and 3. Revision 3 repeated its output hash. Revision 1 and 2 replay hashes matched binaries built from the preceding source.

| Measurement | Result |
| --- | --- |
| First three rack steps for a held 0.4 drop | 0.117, 0.117, 0.108 in both directions |
| Fixed-speed steering sweep at 15 m/s | Peak-to-saturated filtered rack release of 58% in both directions before allocation. The two smallest steering inputs stayed within 10% of revision 2 |
| Fixed-radius speed sweep at 35 m | Filtered rack fell from 0.91 at 6 m/s to 0.43 at 25 m/s in both directions |
| Circuit hard clipping | 0 of 12,000 samples. Maximum sum of directional magnitude, reserved texture peaks and native condition saturation was 0.944 rounded up |
| Longest circuit attenuation | Road texture for 667 ticks (5.56 s), with a maximum loss of 0.19 over the run. Lateral scrub for 84 ticks (0.70 s), with a maximum loss of 0.00074 |
| Mirrored trail-braking kerb stress fixture | Contact detail took priority. Braking and lateral scrub each lost up to 0.08 and were attenuated for up to 164 ticks (1.37 s). Road texture lost up to 0.104 over a longest interval of 175 ticks (1.46 s) |
| Straight asphalt | Peak at most 0.018 and RMS below one-quarter of matched cobble RMS at 30, 60 and 100 km/h |

The qualifying fixtures cover free chassis rotation with throttle held and released, independent reconstruction of front axle velocity, symmetric braking, mirrored longitudinal force imbalance, and the transition from threshold scrub to lock. The kerb stress fixture drives the mixer with prescribed contact signals. Attenuation durations include the 20 ms restoration filter until loss falls below 1e-8.

Export damper saturation and software torque samples for locked braking, crawl and steering corrections with `FTD_GRIP_SWEEP_CSV=/tmp/grip.csv cargo test --release --no-default-features small_corrections`.

## Wheel comparison

Use Profile 1 and the same NDP, NFR, NIN and INT settings for each pass. Check physical restoring direction at 5% game gain in both turns. At 25%, repeat the same trail-braking corner with revision 3 rack-only, revision 2 and the original revision 3 adaptive rack. Record whether front load, grip release and rear catch can be distinguished while crossing the kerb. Compare damper alone, friction and inertia on small corrections before changing the default condition mode. On the CSL DD at 25% game gain (wheelbase FF 51, NDP 50, NFR 0, NIN 0, INT 11), the driver preferred revision 2 over both rack-only and full revision 3. The driver reported slipping more with revision 3. Across its 4,032 forward samples above 5 m/s, the supplemental rear-catch output rounded to zero at four decimal places, while front scrub reached 0.080 and brake scrub reached 0.079 before game gain. The runs used live driver input. The contribution of each cue to the reported handling remains unresolved. Physical direction at low gain and isolated friction and inertia comparisons remain unconfirmed.

The selected driving setup uses 35% game gain, revision 5 braking feedback and 15% extra rear lateral capacity. The driver preferred its turn-in to the 30% setup. Friction and inertia remain optional.
