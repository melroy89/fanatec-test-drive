# Vehicle physics

`drive-sim` owns the simulation clock and Rapier world. Bevy and the headless
runner call `Simulator::tick`; rendering never advances a separate physics world.
Version-1 recordings retain `Car::step`, the original centreline integrator.
Version-2 tapes identify their physics, geometry, parameters and configuration.
Geometry revision 5 adds solid tree trunks and guardrail posts, plus marshal shelters, catch fencing and bridge supports on the Alpine circuit. Replays use the geometry revision recorded in the tape.

## Frames and signs

| Quantity | Convention |
| --- | --- |
| Vehicle frame | Right-handed ISO: +X forward, +Y left, +Z up; origin at the chassis reference point. Metres, kilograms, seconds and radians internally. |
| Engine and Bevy frame | Right-handed, +X right, +Y up, −Z nominal forward. The adapter is `C(x,y,z) = (−y,z,−x)`; its inverse is `Cᵀ(X,Y,Z) = (−Z,−X,Y)`. |
| Positions | `transforms::world_point` applies the basis change and chassis pose, including translation. |
| Directions, forces, free torques | `transforms::world_direction` changes basis and applies chassis rotation, without translation. A rotation changes basis as `C R Cᵀ`. |
| Rotation signs | Positive yaw turns left; positive roll raises the left side; positive pitch lowers the nose. A display labelled *nose-up pitch* must negate internal pitch. |
| Steering | Positive physical steering points the wheels left. Recorded driver input remains positive for driver-right; `physical_steer` converts at the input boundary. |
| Contact frame | Surface normal `n` points out of the contacted surface. Project steered wheel-forward into its tangent plane to obtain unit `t`; wheel-left is `l = n × t`. Force on the vehicle is `Fx·t + Fy·l + Fz·n`; positive aligning moment is about `n`. |
| Surface velocity | `road_velocity` is world-space velocity of the queried surface **at the hit point**. Fixed surfaces return exactly zero. A moving body gives `v_COM + ω × (p − p_COM)`, from the same substep snapshot. A ray hit records this velocity even if the tyre has not reached the surface. No hit resets it to zero. |
| Slip and spin | Subtract surface velocity before projecting contact-point velocity. Positive wheel spin means forward rolling: `Rω = Vlong`. Positive forward-running slip angle means leftward patch velocity and a restoring rightward force. Reverse preserves signed wheel speed and longitudinal slip; slip-angle reporting uses `atan2(Vleft, max(abs(Vlong), 0.1))`. |

Use the shared `transforms` module for vehicle/engine conversions. The existing
course coordinates and compatibility HUD fields (`s`, `x`, `yaw`, `lateral`) retain
their legacy station and driver-right meanings; they do not integrate the chassis.
The visual model's authoring correction belongs at its scene root. Wheel controls
and old tapes retain their input signs.

## Colliders and wheel footprints

Each simulated car has one compound convex chassis collider, with a chamfered
underside, and **zero wheel colliders**. Wheel support uses queries with
`QueryFilter::exclude_collider(chassis_collider)`, including when the query starts
inside the chassis. The second physical car uses the same rule with its own
collider handle. Cones are separate movable rigid bodies; the replay ghost has no
collider.

Each tyre queries five points in a fixed order: centre, ±0.08 m longitudinally and
±0.11 m laterally. The nearest support along suspension-down wins, so a tread edge
can detect a raised kerb even while the centre ray remains over asphalt. Equal
hit depths use collider insertion handles as a tie-break; equal sample depths
retain sample order. This is a finite-width support envelope, not a distributed
contact-pressure solver. Normal force is zero without tyre penetration even when
a longer suspension ray sees a surface ahead.

`RoadMesh` uses shared stations with `step = LENGTH / STATIONS`, shared lateral
bands and shared heights. The complete mesh is welded **before** creating its
single collider with `MERGE_DUPLICATE_VERTICES | FIX_INTERNAL_EDGES`. There are no
independently welded collision chunks. The closed-course seam uses the exact
first station. Rail sections are welded closed volumes with inner/outer walls,
shared joints and end caps, so impacts work from either side. Kerb tops are 0.09 m
above the datum versus 0.05 m asphalt: the intentional 0.04 m step is retained,
including lateral and longitudinal vertical faces.

## Tick and force order

The default 120 Hz gameplay tick performs exactly two 1/240 s world steps. The
480 Hz comparison configuration performs four. `VehicleState::substeps` counts
main-chassis steps once per world step, independently of whether a lead car is
present. Recovery preserves this counter and the gameplay clock.

For each chassis substep:

1. Freeze body poses, velocities and the starting suspension state. Query all tyre
   footprints against that world snapshot; surface velocity includes rotation.
2. Evaluate suspension loads, combined longitudinal/lateral brush forces,
   aligning moments and aerodynamic forces. Accumulate forces in fixed corner
   order (front-left, front-right, rear-left, rear-right), then aerodynamic order.
   Unsprung vertical support and sprung-body support are accounted separately.
3. Perform four semi-implicit rotational microsteps for the engine, clutch,
   reflected shafts and wheels, holding outer-step tyre reaction torques fixed.
   Clutch impulse is bounded by capacity and shaft-speed equalisation; braking
   impulses stop at zero wheel speed. Eight microsteps are available for comparison.
4. Clear Rapier's persistent user-force **and** user-torque accumulators for each
   chassis. Apply each force at its physical world point and each free torque
   once. Assemble both cars before advancing the shared world once. Rapier owns
   sprung-body gravity; unsprung vertical equations include unsprung weight.
5. Step Rapier with the pinned solver settings, then capture body and wheel state.
   Presentation interpolates snapshots; it never feeds interpolated state back
   into physics.

Rapier is pinned in Cargo.lock with enhanced determinism and without parallel
solving. Body/collider insertion order, query ties and force order are fixed.
Canonical state and requested-effect replay comparisons target the same host and
binary; cross-platform bit identity is not assumed.

Track projection is observational. It always updates `car.s`; it does not clamp
world position or reject displacements over 20 m. Closed-course projection chooses
the lap winding nearest the previous station, including reverse seam crossings.
`recover(s)` explicitly selects its requested station and lap winding on the next
tick, rather than interpreting a teleport as ordinary seam traversal. Distances
over half a lap are inherently ambiguous without an explicit recovery station.
Projection alone does not establish that an ordered timing gate was crossed.

## Checks and qualification boundary

```sh
cargo test --release -p drive-sim --locked
cargo test --release --workspace --locked --no-default-features
```

Transform tests check the signed-permutation matrix exactly, both round trips,
cross products, off-centre moments, point/direction translation, steering,
banked contact frames and roll/pitch signs. Boundary tests cover lead-car counter
ownership, recovery and lap winding, large projection changes, finite-width and
longitudinal tyre sampling, kerb lips, and moving-surface velocity before contact.
World tests cover diagonal/station/seam normals, direct/glancing rail impacts,
airborne wheels, slope hold/release and two dynamic chassis. Handling and
qualification tests cover load transfer, bump decay, 32 m mirrored turns, rest,
split-grip differential behaviour, heating, integration comparisons and optimized
two-car tick timing.

The suspension, brush/thermal tyre and powertrain coefficients are initial model
parameters. Passing these focused checks does not qualify every Stage C–G
manoeuvre, presentation frame rate or physical Fanatec force. Human feedback and
hardware acceptance remain separate from simulation and requested-effect traces.

Parameter set 2 gives the rear tyres 30% more lateral force capacity than the front at the same load and surface grip. Longitudinal capacity retains the original limit. Parameter set 1 recordings replay with the original circular combined-slip limit on both axles.

Parameter set 3 uses a 15% rear lateral capacity increase for a balance between turn-in and rear stability.

Parameter set 4 adds road-speed-based automatic shifts. Set 5 uses 20% extra rear lateral capacity to give the rear tyres a little more cornering margin. Set 6 introduced a 90 ms torque interruption and 90 ms of progressive clutch take-up. Recordings made with set 7 retain their firmer shift timing. Paddle shifts respect the clutch pedal and reject over-revs. Recordings retain their saved setup.

## Current handling

Set 8 adds load-sensitive automatic shifts. Set 9 adds independent service-brake
limits for each rolling wheel. ABS reduces brake torque according to contact speed
and steering demand. It cannot accelerate a locked wheel. The independent rear
handbrake and low-speed stopping below 1.5 m/s bypass regulation.

Set 10 adds wheel inertia and traction control. The four 40 kg wheel assemblies contribute to longitudinal
and lateral inertia. The model scales net driving forces in the chassis plane by
sprung mass divided by total mass, preserving the moments at the contact patches.
Rapier still uses the sprung body for collisions. Wheel centres move along the
suspension axis, with transverse road support approximated at the chassis centre
of mass. Equal suspension compression now changes left and right toe in opposite
directions.

Traction control reduces positive engine torque for loaded rear tyres in forward
gears. Intervention ramps in from 2 to 5 m/s and from 10% to 30% driven slip.
These thresholds are simulation tuning choices. The model has no measured
tyre curves or individual suspension linkage geometry for a specific production car.

Set 11 adds cornering ABS. Front ABS uses each tyre’s lateral slip angle to reserve
grip for steering. Rear braking slip can rise from 4% to 6% during a turn.
Arrow keys retain full low-speed steering and request a smaller angle at speed
to reduce scrub. Braking allows a tighter turn. The game records the resulting
steering command, so replay does not apply the adjustment twice. Steering wheel
input retains its calibrated range.

New drives use set 14. The Sport chassis centre of mass sits 0.12 m below
the chassis origin to reduce the roll moment during sharp corrections.
Ride height, suspension mounts, hull geometry and the Touring car are unchanged.

Set 13 adjusts cold grip. Below 70 °C on dry asphalt, kerbs and cobbles, both
axles retain more grip for turning, braking and acceleration. At 20 °C the
temperature multiplier rises from 0.90 to 0.96. Ice patches, grass, other
road conditions and the hot tyre curve retain the previous calibration.

In set 12, on dry asphalt, kerbs and cobbles the lateral force
limits rise by 9% at the front and 11% at the rear relative to set 11. Dry
cobbles apply an additional 1.16 multiplier, retaining about 85% of asphalt
lateral capacity at equal load and temperature. Longitudinal limits are
unchanged. Across road conditions, rear ABS progressively lowers the braking
slip target when that tyre's lateral slip angle rises from 0.085 to 0.155 rad.
These values are handling calibration choices, not measurements of a specific tyre.
