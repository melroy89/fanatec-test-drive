//! Version 2 world-space vehicle simulation. No render clock or hardware is used here.
use crate::geometry::{self, RoadMesh};
use crate::transforms::{self as tf, Pose, V};
use crate::{Car, DT, Effect, Input, LENGTH, Surface, Track, direction, surface, wrap};
use rapier3d_f64::{
    na::{Point3, UnitQuaternion},
    prelude::*,
};
use serde::{Deserialize, Serialize};
pub const PHYSICS_VERSION: u32 = 2;
pub const GEOMETRY_VERSION: u32 = 12;
// Recordings from the predictive cone-contact trial retain their original physics.
pub const PREDICTIVE_CONE_VERSION: u32 = 7;
// Rail faces and posts collide with the hull but cannot support the suspension.
const GUARDRAIL: u128 = 1;
pub const PARAMETER_VERSION: u32 = 14;
pub const SUB_DT: f64 = 1. / 240.;
const G: f64 = 9.81;
pub const R: f64 = 0.33;
const IW: f64 = 1.6;
const WHEEL_MASS: f64 = 40.;
const UNSPRUNG_MASS: f64 = 4. * WHEEL_MASS;
// cone.glb uses a base-level origin, 0.25 m below the simulation body origin.
fn slalom_cone_shape() -> SharedShape {
    let mut points = Vec::new();
    for y in [-0.25, -0.131] {
        for x in [-1., 1.] {
            for z in [-1., 1.] {
                points.push(Point3::new(x * 0.238, y, z * 0.188));
                points.push(Point3::new(x * 0.188, y, z * 0.238));
            }
        }
    }
    for i in 0..12 {
        let (sin, cos) = (i as f64 * std::f64::consts::TAU / 12.).sin_cos();
        points.push(Point3::new(0.066 * cos, 0.345, 0.066 * sin));
    }
    SharedShape::convex_hull(&points).expect("nondegenerate traffic cone hull")
}

/// Arrow keys have no intermediate position. Keep full parking lock, then
/// taper the commanded angle with speed squared to limit front tyre scrub.
/// Braking permits more turn-in as the front axle loads up.
pub fn keyboard_steer(direction: f64, speed: f64, brake: f64) -> f64 {
    let angle = 0.055 + 17. / speed.powi(2).max(1.) + brake * 0.085;
    direction * (angle / tf::physical_steer(1.).abs()).min(1.)
}

fn gear_ratio(gear: i8) -> f64 {
    (match gear {
        -1 => -3.1,
        0 => 0.,
        g => [3.2, 2.1, 1.5, 1.18, 0.95, 0.78][(g - 1) as usize],
    }) * 3.7
}
const IE: f64 = 0.32;
pub const ANCHORS: [[f64; 3]; 4] = [
    [1.3, 0.78, -0.05],
    [1.3, -0.78, -0.05],
    [-1.3, 0.78, -0.05],
    [-1.3, -0.78, -0.05],
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum Vehicle {
    #[default]
    Sport,
    Touring,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum Differential {
    #[default]
    Open,
    Lsd,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
pub enum RoadCondition {
    #[default]
    Dry,
    Wet,
    Gravel,
    Snow,
    Ice,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum RearGrip {
    #[default]
    Original,
    Plus30,
    Plus15,
    Plus20,
}

// Older recordings used a boolean for the first two setups.
fn write_rear_grip<S: serde::Serializer>(value: &RearGrip, s: S) -> Result<S::Ok, S::Error> {
    match value {
        RearGrip::Original => s.serialize_bool(false),
        RearGrip::Plus30 => s.serialize_bool(true),
        RearGrip::Plus15 | RearGrip::Plus20 => value.serialize(s),
    }
}
fn read_rear_grip<'de, D: serde::Deserializer<'de>>(d: D) -> Result<RearGrip, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Legacy(bool),
        Named(RearGrip),
    }
    Ok(match Stored::deserialize(d)? {
        Stored::Legacy(false) => RearGrip::Original,
        Stored::Legacy(true) => RearGrip::Plus30,
        Stored::Named(value) => value,
    })
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Config {
    pub vehicle: Vehicle,
    pub differential: Differential,
    pub road: RoadCondition,
    pub lead_car: bool,
    #[serde(
        default,
        rename = "wider_rear_tyres",
        serialize_with = "write_rear_grip",
        deserialize_with = "read_rear_grip"
    )]
    pub rear_grip: RearGrip,
    #[serde(default)]
    pub road_speed_shifts: bool,
    #[serde(default)]
    pub coordinated_shifts: bool,
    #[serde(default)]
    pub firm_shifts: bool,
    #[serde(default)]
    pub adaptive_shifts: bool,
    #[serde(default)]
    pub anti_lock_brakes: bool,
    #[serde(default)]
    pub coupled_wheels: bool,
    #[serde(default)]
    pub cornering_abs: bool,
    #[serde(default)]
    pub balanced_tyres: bool,
    #[serde(default)]
    pub cold_dry_grip: bool,
    #[serde(default)]
    pub lower_sport_com: bool,
    pub chassis_hz: u32,
    pub rotational_steps: u32,
}
impl Config {
    fn dry_pavement(self, surface: Surface) -> bool {
        self.road == RoadCondition::Dry
            && matches!(surface, Surface::Asphalt | Surface::Cobbles | Surface::Kerb)
    }

    fn temperature_factor(self, surface: Surface, tread_c: f64) -> f64 {
        // At 20 °C retain 96% of peak grip on dry pavement, on both axles.
        let loss = if self.cold_dry_grip && self.dry_pavement(surface) && tread_c < 70. {
            0.000016
        } else {
            0.00004
        };
        (1. - loss * (tread_c - 70.).powi(2)).clamp(0.7, 1.)
    }

    fn shift_duration(self) -> f64 {
        if self.firm_shifts { 0.225 } else { 0.18 }
    }
    pub fn parameter_version(self) -> u32 {
        match self.rear_grip {
            _ if self.lower_sport_com => PARAMETER_VERSION,
            _ if self.cold_dry_grip => 13,
            _ if self.balanced_tyres => 12,
            _ if self.cornering_abs => 11,
            _ if self.coupled_wheels => 10,
            _ if self.anti_lock_brakes => 9,
            _ if self.adaptive_shifts => 8,
            _ if self.firm_shifts => 7,
            _ if self.coordinated_shifts => 6,
            RearGrip::Plus20 => 5,
            _ if self.road_speed_shifts => 4,
            RearGrip::Original => 1,
            RearGrip::Plus30 => 2,
            RearGrip::Plus15 => 3,
        }
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            vehicle: Vehicle::Sport,
            differential: Differential::Open,
            road: RoadCondition::Dry,
            lead_car: false,
            rear_grip: RearGrip::Plus20,
            road_speed_shifts: true,
            coordinated_shifts: true,
            firm_shifts: false,
            adaptive_shifts: true,
            anti_lock_brakes: true,
            coupled_wheels: true,
            cornering_abs: true,
            balanced_tyres: true,
            cold_dry_grip: true,
            lower_sport_com: true,
            chassis_hz: 240,
            rotational_steps: 4,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Parameters {
    pub mass: f64,
    pub spring: f64,
    pub bump_damping: f64,
    pub rebound_damping: f64,
    pub motion_ratio: f64,
    pub anti_roll: f64,
    pub preload: f64,
    pub min_length: f64,
    pub max_length: f64,
    pub caster: f64,
    pub trail: f64,
    pub toe: f64,
    pub camber: f64,
    pub anti_dive: f64,
    pub anti_squat: f64,
    pub drag_area: f64,
    pub front_lift_area: f64,
    pub rear_lift_area: f64,
}
impl Parameters {
    pub fn for_vehicle(v: Vehicle) -> Self {
        let mass = if v == Vehicle::Sport { 1200. } else { 1450. };
        Self {
            mass,
            spring: 34000.,
            bump_damping: 2800.,
            rebound_damping: 3600.,
            motion_ratio: 0.9,
            anti_roll: 6500.,
            preload: (mass - UNSPRUNG_MASS) * G / 4.,
            min_length: 0.12,
            max_length: 0.46,
            caster: 6_f64.to_radians(),
            trail: 0.035,
            toe: 0.001,
            camber: -0.015,
            anti_dive: 0.12,
            anti_squat: 0.08,
            drag_area: 0.65,
            front_lift_area: 0.25,
            rear_lift_area: 0.45,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WheelState {
    pub length: f64,
    pub vertical_speed: f64,
    pub omega: f64,
    pub spin: f64,
    pub steer: f64,
    pub camber: f64,
    pub load: f64,
    pub force: [f64; 3],
    pub aligning: f64,
    #[serde(skip)] // Transient mixer input; preserve legacy tape hashes.
    pub grip_demand: f64,
    #[serde(skip)]
    pub contact_vx: f64,
    /// World-space support point and unit normal for presentation effects.
    #[serde(skip)]
    pub contact_patch: Option<[[f64; 3]; 2]>,
    #[serde(skip)]
    pub longitudinal_slip: f64,
    pub slip_angle: f64,
    pub bristle: [f64; 2],
    pub tread_c: f64,
    pub bulk_c: f64,
    pub contact: bool,
    #[serde(default)]
    pub material: Option<Surface>,
    pub hub: [f64; 3],
    pub road_velocity: [f64; 3],
    #[serde(default = "unloaded_radius")]
    pub rolling_radius_visual: f64,
}
fn unloaded_radius() -> f64 {
    R
}
impl Default for WheelState {
    fn default() -> Self {
        Self {
            length: 0.3,
            vertical_speed: 0.,
            omega: 0.,
            spin: 0.,
            steer: 0.,
            camber: 0.,
            load: 0.,
            force: [0.; 3],
            aligning: 0.,
            grip_demand: 0.,
            contact_vx: 0.,
            contact_patch: None,
            longitudinal_slip: 0.,
            slip_angle: 0.,
            bristle: [0.; 2],
            tread_c: 20.,
            bulk_c: 20.,
            contact: false,
            material: None,
            hub: [0.; 3],
            road_velocity: [0.; 3],
            rolling_radius_visual: R,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheels: Option<[WheelState; 4]>,
    pub position: [f64; 3],
    pub orientation: [f64; 4],
    pub velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VehicleState {
    pub objects: Vec<ObjectState>,
    pub position: [f64; 3],
    pub orientation: [f64; 4],
    pub velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub wheels: [WheelState; 4],
    pub engine_omega: f64,
    pub shaft_omega: f64,
    pub clutch_torque: f64,
    /// Combustion torque after shift assistance, before idle control and clutch transfer.
    #[serde(skip)]
    pub engine_drive_torque_nm: f64,
    pub gear: i8,
    pub shift_seconds: f64,
    pub substeps: u64,
    pub alignment: f64,
    pub surface_cue: f64,
}
impl Default for VehicleState {
    fn default() -> Self {
        Self {
            objects: vec![],
            position: [0.; 3],
            orientation: [0., 0., 0., 1.],
            velocity: [0.; 3],
            angular_velocity: [0.; 3],
            wheels: [WheelState::default(); 4],
            engine_omega: 90.,
            shaft_omega: 0.,
            clutch_torque: 0.,
            engine_drive_torque_nm: 0.,
            gear: 1,
            shift_seconds: 0.,
            substeps: 0,
            alignment: 0.,
            surface_cue: 0.,
        }
    }
}
#[derive(Clone, Copy)]
struct Contact {
    collider: ColliderHandle,
    p: Point3<f64>,
    n: V,
    velocity: V,
    distance: f64,
}
pub struct Simulator {
    geometry_version: u32,
    pub config: Config,
    pub parameters: Parameters,
    pub state: VehicleState,
    pipeline: PhysicsPipeline,
    islands: IslandManager,
    broad: BroadPhaseMultiSap,
    narrow: NarrowPhase,
    pub bodies: RigidBodySet,
    pub colliders: ColliderSet,
    impulse: ImpulseJointSet,
    multibody: MultibodyJointSet,
    ccd: CCDSolver,
    queries: QueryPipeline,
    road: ColliderHandle,
    meadow: ColliderHandle,
    reactions: Vec<(RigidBodyHandle, Point3<f64>, V, V)>,
    pub chassis: RigidBodyHandle,
    pub chassis_collider: ColliderHandle,
    pub cones: Vec<RigidBodyHandle>,
    pub lead: Option<RigidBodyHandle>,
    track: Track,
    centreline: Vec<(V, V)>,
    lead_vehicle: Option<VehicleContext>,
    recovery_station: Option<f64>,
    shift_request_ticks: i8,
}
struct VehicleContext {
    body: RigidBodyHandle,
    collider: ColliderHandle,
    state: VehicleState,
    parameters: Parameters,
}
fn insert_chassis(
    bodies: &mut RigidBodySet,
    colliders: &mut ColliderSet,
    pose: Pose,
    mass: f64,
    com_y: f64,
) -> (RigidBodyHandle, ColliderHandle) {
    let body = bodies.insert(
        RigidBodyBuilder::dynamic()
            .position(pose)
            .can_sleep(false)
            .ccd_enabled(true)
            .build(),
    );
    let mut hull = vec![];
    for x in [-0.86, 0.86] {
        for z in [-1.95, 1.95] {
            hull.push(Point3::new(x, 0.42, z));
            hull.push(Point3::new(x, -0.25, z));
            hull.push(Point3::new(x * 0.85, -0.36, z * 0.93));
        }
    }
    let shape = SharedShape::convex_hull(&hull).unwrap();
    let collider = colliders.insert_with_parent(
        ColliderBuilder::compound(vec![(Pose::identity(), shape)])
            .mass_properties(MassProperties::new(
                Point3::new(0., com_y, 0.),
                mass - UNSPRUNG_MASS,
                V::new(1900., 1900., 600.) * ((mass - UNSPRUNG_MASS) / 1040.),
            ))
            .friction(0.5)
            .restitution(0.05)
            .build(),
        body,
        bodies,
    );
    (body, collider)
}
pub fn surface_velocity(body: Option<&RigidBody>, p: Point3<f64>) -> V {
    body.filter(|b| !b.is_fixed()).map_or(V::zeros(), |b| {
        *b.linvel() + b.angvel().cross(&(p - b.center_of_mass()))
    })
}
/// Capacity and equalisation impulse, including the reflected wheel inertia.
pub fn clutch_impulse(engine: f64, wheel: f64, ratio: f64, capacity: f64, dt: f64) -> f64 {
    if ratio == 0. {
        return 0.;
    }
    ((engine - ratio * wheel) / (1. / IE + ratio * ratio / (2. * IW)))
        .clamp(-capacity * dt, capacity * dt)
}
pub fn brake_step(omega: f64, torque: f64, inertia: f64, dt: f64) -> f64 {
    omega - omega.signum() * (torque.abs() * dt / inertia).min(omega.abs())
}
fn spawn_height(track: Track, station: f64) -> f64 {
    geometry::height(track, station, 0.) - ANCHORS[0][2] + WheelState::default().length + R
}
impl Simulator {
    pub fn geometry_version(&self) -> u32 {
        self.geometry_version
    }
    pub fn track(&self) -> Track {
        self.track
    }
    pub fn new(track: Track, config: Config) -> Self {
        Self::with_geometry(track, config, GEOMETRY_VERSION)
    }
    pub fn with_geometry(track: Track, config: Config, version: u32) -> Self {
        assert!([240, 480].contains(&config.chassis_hz));
        assert!([4, 8].contains(&config.rotational_steps));
        let parameters = Parameters::for_vehicle(config.vehicle);
        let step = LENGTH / geometry::STATIONS as f64;
        let mut bodies = RigidBodySet::new();
        let mut colliders = ColliderSet::new();
        let mesh = RoadMesh::with_version(track, version);
        let flags = TriMeshFlags::MERGE_DUPLICATE_VERTICES | TriMeshFlags::FIX_INTERNAL_EDGES;
        let road = colliders.insert(
            ColliderBuilder::trimesh_with_flags(
                mesh.vertices.into_iter().map(Point3::from).collect(),
                mesh.triangles,
                flags,
            )
            .expect("valid road mesh")
            .friction(0.8)
            .build(),
        );
        let meadow = colliders.insert(
            ColliderBuilder::cuboid(2000., 0.5, 2000.)
                .translation(V::new(0., -0.5, 0.))
                .build(),
        );
        let (origin, yaw) = geometry::garage_pose(track);
        let garage = Pose::from_parts(
            V::from(origin).into(),
            UnitQuaternion::from_axis_angle(&V::y_axis(), yaw),
        );
        // Local dimensions from pit-garages.glb. Keep the apron in front of the shutters clear.
        for (center, half) in [
            ([0., 0.12, 0.], [11.8, 0.12, 3.4]),    // foundation
            ([0., 2., -0.12], [11.4, 1.9, 2.93]),   // closed service bays
            ([0., 3.96, 0.55], [11.9, 0.24, 3.95]), // canopy
        ] {
            colliders.insert(
                ColliderBuilder::cuboid(half[0], half[1], half[2])
                    .position(garage * Pose::translation(center[0], center[1], center[2]))
                    .build(),
            );
        }
        for board in geometry::braking_boards(track) {
            for (center, size) in [
                (board.face, geometry::BOARD_SIZE),
                (board.post, geometry::POST_SIZE),
            ] {
                let [x, y, z] = size.map(|v| v * board.scale * 0.5);
                colliders.insert(
                    ColliderBuilder::cuboid(x, y, z)
                        .position(Pose::from_parts(
                            V::from(center).into(),
                            UnitQuaternion::from_axis_angle(&V::y_axis(), board.yaw),
                        ))
                        .build(),
                );
            }
        }
        // A welded rail mesh. The inner and outer walls both receive impacts.
        for side in [-1., 1.] {
            let mut rail = geometry::rail_mesh(track, side, version);
            // Mirroring the left rail reverses every face normal. Restore outward
            // winding so internal-edge correction cannot pin the nose under the top.
            if track == Track::Circuit && version >= 11 && side < 0. {
                for triangle in &mut rail.triangles {
                    triangle.swap(1, 2);
                }
            }
            // Keep the upper edge above the body during a glancing strike.
            // Otherwise a rolling chassis can ride onto the horizontal cap,
            // turning the next lateral impact into an upward impulse.
            if track == Track::Circuit && version >= 12 {
                for pair in rail.vertices.chunks_exact_mut(2) {
                    pair[1][1] = 1.50;
                }
            }
            let verts = rail.vertices.into_iter().map(Point3::from).collect();
            let tris = rail.triangles;
            colliders.insert(
                ColliderBuilder::trimesh_with_flags(verts, tris, flags)
                    .unwrap()
                    .friction(if geometry::alpine_rails(track, version) {
                        0.1
                    } else {
                        0.3
                    })
                    // Use the steel friction directly instead of averaging with the chassis.
                    .friction_combine_rule(if track == Track::Circuit && version >= 10 {
                        CoefficientCombineRule::Min
                    } else {
                        CoefficientCombineRule::Average
                    })
                    .user_data(GUARDRAIL)
                    .build(),
            );
        }
        if version >= 5 {
            use crate::scenery;
            for tree in scenery::forest(track) {
                let [x, _, z] = tree.base;
                let half = tree.height * 0.5;
                colliders.insert(
                    ColliderBuilder::cone(half, tree.radius())
                        .translation(V::new(x, half, z))
                        .build(),
                );
            }
            let mut blocks = scenery::huts(track);
            let post_start = blocks.len();
            blocks.extend(scenery::guardrail_posts(track, version));
            let posts = post_start..blocks.len();
            blocks.extend(scenery::bridge_supports(track));
            for fence in scenery::fences(track) {
                let mut wire = scenery::Block {
                    center: fence.footing.center,
                    size: [0.07, scenery::FENCE_HEIGHT - 0.72, fence.footing.size[2]],
                    yaw: fence.footing.yaw,
                };
                wire.center[1] = 0.72 + wire.size[1] / 2.;
                blocks.extend([fence.footing, wire]);
            }
            for (index, b) in blocks.into_iter().enumerate() {
                let [x, y, z] = b.size.map(|v| v / 2.);
                colliders.insert(
                    ColliderBuilder::cuboid(x, y, z)
                        .user_data(if posts.contains(&index) { GUARDRAIL } else { 0 })
                        .position(Pose::from_parts(
                            V::from(b.center).into(),
                            UnitQuaternion::from_axis_angle(&V::y_axis(), b.yaw),
                        ))
                        .build(),
                );
            }
        }
        let mut cones = vec![];
        if track.has_slalom() {
            let shape = if version >= 8 {
                slalom_cone_shape()
            } else {
                SharedShape::cone(0.25, 0.15)
            };
            for n in 0..14 {
                let p = geometry::vertex(
                    track,
                    182. + n as f64 * 3.5,
                    if n % 2 == 0 { -2.7 } else { 2.7 },
                    0.3,
                );
                let body = RigidBodyBuilder::dynamic().translation(V::from(p));
                let body = if version >= 8 {
                    body.angular_damping(0.8).ccd_enabled(true)
                } else if version == PREDICTIVE_CONE_VERSION {
                    body.soft_ccd_prediction(0.15)
                } else {
                    body.ccd_enabled(true)
                };
                let h = bodies.insert(body.build());
                colliders.insert_with_parent(
                    ColliderBuilder::new(shape.clone()).mass(2.).build(),
                    h,
                    &mut bodies,
                );
                cones.push(h);
            }
        }
        let lead_vehicle = config.lead_car.then(|| {
            let p = geometry::vertex(track, 22., 0., spawn_height(track, 22.));
            let pose = Pose::from_parts(
                V::from(p).into(),
                UnitQuaternion::from_axis_angle(
                    &V::y_axis(),
                    std::f64::consts::PI - direction(track, 22.),
                ),
            );
            let parameters = Parameters::for_vehicle(Vehicle::Touring);
            let (body, collider) =
                insert_chassis(&mut bodies, &mut colliders, pose, parameters.mass, 0.);
            VehicleContext {
                body,
                collider,
                state: VehicleState::default(),
                parameters,
            }
        });
        let lead = lead_vehicle.as_ref().map(|v| v.body);
        let p = geometry::vertex(track, 0., 0., spawn_height(track, 0.));
        let pose = Pose::from_parts(
            V::from(p).into(),
            UnitQuaternion::from_axis_angle(
                &V::y_axis(),
                std::f64::consts::PI - direction(track, 0.),
            ),
        );
        // Lower the Sport mass centre without moving the hull or suspension hardpoints.
        let com_y = if config.lower_sport_com && config.vehicle == Vehicle::Sport {
            -0.12
        } else {
            0.
        };
        let (chassis, chassis_collider) =
            insert_chassis(&mut bodies, &mut colliders, pose, parameters.mass, com_y);
        let mut queries = QueryPipeline::new();
        queries.update(&colliders);
        let mut this = Self {
            geometry_version: version,
            config,
            parameters,
            state: VehicleState::default(),
            pipeline: PhysicsPipeline::new(),
            islands: IslandManager::new(),
            broad: BroadPhaseMultiSap::new(),
            narrow: NarrowPhase::new(),
            bodies,
            colliders,
            impulse: ImpulseJointSet::new(),
            multibody: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            queries,
            road,
            meadow,
            reactions: vec![],
            chassis,
            chassis_collider,
            cones,
            lead,
            track,
            lead_vehicle,
            recovery_station: None,
            shift_request_ticks: 0,
            centreline: (0..geometry::STATIONS)
                .map(|n| {
                    let a = V::from(geometry::vertex(track, n as f64 * step, 0., 0.));
                    let b = V::from(geometry::vertex(track, (n + 1) as f64 * step, 0., 0.));
                    (a, b - a)
                })
                .collect(),
        };
        this.snapshot();
        this
    }
    fn contact(&self, origin: Point3<f64>, down: V, max: f64) -> Option<Contact> {
        let ray = Ray::new(origin, down);
        let mut best: Option<(ColliderHandle, RayIntersection)> = None;
        self.queries.intersections_with_ray(
            &self.bodies,
            &self.colliders,
            &ray,
            max,
            true,
            QueryFilter::default().exclude_collider(self.chassis_collider),
            |h, hit| {
                if self.geometry_version >= 6 && self.colliders[h].user_data == GUARDRAIL {
                    return true;
                }
                let key = |h: ColliderHandle, hit: &RayIntersection| {
                    (hit.time_of_impact, h.into_raw_parts())
                };
                if best.as_ref().is_none_or(|(b, i)| key(h, &hit) < key(*b, i)) {
                    best = Some((h, hit));
                }
                true
            },
        );
        best.map(|(h, hit)| {
            let p = ray.point_at(hit.time_of_impact);
            let body = self.colliders[h].parent().map(|b| &self.bodies[b]);
            Contact {
                collider: h,
                p,
                n: hit.normal.try_normalize(1e-10).unwrap_or(-down),
                velocity: surface_velocity(body, p),
                distance: hit.time_of_impact,
            }
        })
    }
    /// Five-point support envelope: a 0.16 m long, 0.22 m wide tyre footprint.
    /// Highest support wins; equal depths retain the fixed sample order.
    fn footprint(
        &self,
        origin: Point3<f64>,
        down: V,
        forward: V,
        left: V,
        max: f64,
    ) -> Option<Contact> {
        let mut best: Option<Contact> = None;
        for (long, lateral) in [(0., 0.), (0.08, 0.), (-0.08, 0.), (0., 0.11), (0., -0.11)] {
            if let Some(hit) = self.contact(origin + forward * long + left * lateral, down, max) {
                if best.is_none_or(|b| hit.distance + 1e-8 < b.distance) {
                    best = Some(hit);
                }
            }
        }
        best
    }
    pub fn recovery_pending(&self) -> bool {
        self.recovery_station.is_some()
    }
    pub fn recover(&mut self, s: f64) {
        self.shift_request_ticks = 0;
        let p = geometry::vertex(self.track, s, 0., spawn_height(self.track, s));
        let b = &mut self.bodies[self.chassis];
        b.set_position(
            Pose::from_parts(
                V::from(p).into(),
                UnitQuaternion::from_axis_angle(
                    &V::y_axis(),
                    std::f64::consts::PI - direction(self.track, s),
                ),
            ),
            true,
        );
        b.set_linvel(V::zeros(), true);
        b.set_angvel(V::zeros(), true);
        b.reset_forces(true);
        b.reset_torques(true);
        let substeps = self.state.substeps;
        self.state = VehicleState {
            substeps,
            ..Default::default()
        };
        self.recovery_station = Some(s);
        self.snapshot();
    }
    pub fn tick(&mut self, car: &mut Car, input: Input) -> Effect {
        // Explicit recovery selects the winding; ordinary projection picks the nearest lap.
        if let Some(station) = self.recovery_station.take() {
            car.s = station;
        }
        let mut input = Input {
            steer: input.steer.clamp(-1., 1.),
            gas: input.gas.clamp(0., 1.),
            brake: input.brake.clamp(0., 1.),
            ..input
        };
        if input.shift != 0 && self.state.shift_seconds <= 0. {
            let candidate = self.state.gear.saturating_add(input.shift).clamp(-1, 6);
            if !self.config.coordinated_shifts || self.shift_allowed(candidate, car.speed, false) {
                self.state.gear = candidate;
                self.state.shift_seconds = self.config.shift_duration();
            }
            car.manual = true;
        }
        // Change direction only once the chassis and driven wheels have stopped.
        // A wheel may still be spinning freely after a nose-first impact.
        if !car.manual && input.gas > 0. && input.reverse != (self.state.gear < 0) {
            input.gas = 0.;
            input.brake = 1.;
            self.shift_request_ticks = 0;
            if car.speed.abs() < 0.25
                && self.state.shift_seconds <= 0.
                && self.state.wheels[2..]
                    .iter()
                    .all(|w| w.omega.abs() * R < 0.5)
            {
                self.state.gear = if input.reverse { -1 } else { 1 };
                self.state.shift_seconds = self.config.shift_duration();
            }
        } else if !car.manual && self.state.gear > 0 && self.state.shift_seconds <= 0. {
            // The engine can flare with the clutch open, and the driven wheels can
            // spin or lock. Road speed predicts coupled RPM in the selected gear.
            let shift_omega = if self.config.road_speed_shifts {
                car.speed.max(0.) / R * gear_ratio(self.state.gear)
            } else {
                self.state.engine_omega
            };
            let rpm = shift_omega * 60. / std::f64::consts::TAU;
            let (upshift, downshift) = if self.config.adaptive_shifts {
                // Keep the post-shift road RPM above the full-load downshift
                // threshold, even if the driver reapplies throttle immediately.
                // Near the limiter, allow an earlier shift only once the road
                // speed can support it. Wheelspin alone must not select a gear.
                let engine_rpm = self.state.engine_omega * 60. / std::f64::consts::TAU;
                let flare = ((engine_rpm - 5800.) / 600.).clamp(0., 1.);
                let up = (3500. + 1300. * input.gas).min(4800. - 1000. * flare);
                (up, 1450. + 700. * input.gas)
            } else if self.config.road_speed_shifts {
                (2700. + 3500. * input.gas, 1300. + 1900. * input.gas)
            } else {
                (6200., 1800.)
            };
            // Lifting to corner or braking should not request a taller gear.
            let accelerating = input.gas > 0.02 && input.brake < 0.05 && input.clutch < 0.05;
            let request: i8 = if rpm > upshift
                && self.state.gear < 6
                && (!self.config.adaptive_shifts || accelerating)
            {
                1
            } else if rpm < downshift && self.state.gear > 1 {
                -1
            } else {
                0
            };
            if request != self.shift_request_ticks.signum() {
                self.shift_request_ticks = 0;
            }
            self.shift_request_ticks += request;
            // Require a sustained request for a quarter second at 120 Hz.
            let confirm_ticks = if self.config.road_speed_shifts { 30 } else { 1 };
            if self.shift_request_ticks.abs() >= confirm_ticks {
                let candidate = self.state.gear + request;
                if !self.config.coordinated_shifts || self.shift_allowed(candidate, car.speed, true)
                {
                    self.state.gear = candidate;
                    self.state.shift_seconds = self.config.shift_duration();
                }
                self.shift_request_ticks = 0;
            }
        }
        let dt = 1. / self.config.chassis_hz as f64;
        for _ in 0..self.config.chassis_hz / 120 {
            self.substep(input, dt, car.tick);
        }
        self.project(car);
        car.tick += 1;
        car.metres += V::from(self.state.velocity).norm() * DT;
        car.gear = self.state.gear.max(0) as u8;
        car.contacts = self
            .state
            .wheels
            .map(|w| w.material.unwrap_or(Surface::Air));
        car.slip = self.state.wheels.map(|w| w.slip_angle);
        car.alignment_clipped = self.state.alignment.abs() > 384.;
        car.dynamics = Some(self.state.clone());
        // Alignment and texture remain independently observable even when combined.
        Effect {
            kind: 1,
            coeff: 0,
            level: (self.state.alignment + self.state.surface_cue).clamp(-384., 384.) as i16,
            period: 0,
            gain: 100,
        }
    }
    fn assemble(&mut self, input: Input, dt: f64) {
        let p = self.parameters;
        let b = &self.bodies[self.chassis];
        let pose = *b.position();
        let velocity = *b.linvel();
        let angular = *b.angvel();
        let com = *b.center_of_mass();
        let up = tf::world_direction(&pose, V::z());
        let mut forces = vec![];
        let mut torques = V::zeros();
        let mut reaction = [0.; 4];
        let mut assembly = self.state.wheels; // Freeze all corner state before evaluating forces.
        let lengths = self.state.wheels.map(|w| w.length);
        let nominal = tf::physical_steer(input.steer);
        for n in 0..4 {
            let anchor = tf::world_point(&pose, V::from(ANCHORS[n]));
            let w = &mut assembly[n];
            let left = if n % 2 == 0 { 1. } else { -1. };
            let steer = if n < 2 && nominal.abs() > 1e-6 {
                let radius = 2.6 / nominal.tan();
                (2.6 / (radius - left * 0.78)).atan()
            } else {
                0.
            };
            // Compression changes toe symmetrically across the axle.
            let bump = (0.3 - w.length) * 0.02;
            w.steer = steer
                + left * p.toe
                + if self.config.coupled_wheels {
                    left * bump
                } else {
                    bump
                };
            w.camber = left * (p.camber - (0.3 - w.length) * 0.1) + w.steer.sin() * p.caster;
            let hub = anchor - up * w.length;
            w.hub = hub.coords.into();
            let forward = tf::world_direction(&pose, V::new(w.steer.cos(), w.steer.sin(), 0.));
            let hit = self.footprint(
                anchor,
                -up,
                forward,
                up.cross(&forward),
                p.max_length + R + 0.12,
            );
            w.contact_patch = None;
            w.contact = false;
            w.material = None;
            w.rolling_radius_visual = R;
            let spring = (p.preload + p.spring * p.motion_ratio.powi(2) * (0.3 - w.length)
                - if w.vertical_speed < 0. {
                    p.bump_damping * w.vertical_speed
                } else {
                    p.rebound_damping * w.vertical_speed
                }
                + p.anti_roll * (lengths[n ^ 1] - w.length)
                + 180000. * (p.min_length - w.length).max(0.).powi(2)
                - 180000. * (w.length - p.max_length).max(0.).powi(2))
            .max(0.);
            // Unsprung vertical acceleration; outer tyre support is counted here, not twice on chassis.
            let mut tire_support = 0.;
            let mut axial_support = 0.;
            w.force = [0.; 3];
            w.aligning = 0.;
            w.grip_demand = 0.;
            w.contact_vx = 0.;
            w.longitudinal_slip = 0.;
            w.road_velocity = [0.; 3];
            w.load = 0.;
            if let Some(h) = hit {
                w.road_velocity = h.velocity.into();
                let relative = velocity + angular.cross(&(h.p - com)) - h.velocity;
                let (t, l) = tf::contact_frame(
                    tf::world_direction(&pose, V::new(w.steer.cos(), w.steer.sin(), 0.)),
                    h.n,
                );
                let vx = relative.dot(&t);
                let vy = relative.dot(&l);
                let penetration = (w.length + R - h.distance).max(0.);
                w.rolling_radius_visual = ((hub - h.p).dot(&h.n)).clamp(0., R);
                tire_support = if penetration > 0. {
                    (220000. * penetration - 2200. * (relative.dot(&h.n) - w.vertical_speed))
                        .max(0.)
                        .min(24000.)
                } else {
                    0.
                };
                if penetration > 0. {
                    w.contact = true;
                    w.load = tire_support;
                    let slip = [R * w.omega - vx, -vy];
                    if tire_support > 0. {
                        w.contact_patch = Some([h.p.coords.into(), h.n.into()]);
                        w.contact_vx = vx;
                        w.longitudinal_slip = slip[0] / vx.abs().max(2.);
                    }
                    let decay = vx.abs() / 0.3;
                    for j in 0..2 {
                        w.bristle[j] = (w.bristle[j] + slip[j] * dt) / (1. + decay * dt);
                    }
                    let mut fx = 180000. * w.bristle[0] + 120. * slip[0];
                    let mut fy = 160000. * w.bristle[1] + 120. * slip[1] + w.camber * 1800.;
                    let [station, lateral_offset] = self.nearest(h.p.coords, 0.);
                    let mat = if h.collider == self.road {
                        surface(self.track, station, lateral_offset)
                    } else if h.collider == self.meadow {
                        Surface::Grass
                    } else {
                        Surface::Object
                    };
                    w.material = Some(mat);
                    let mut mu = match mat {
                        Surface::Ice => 0.17,
                        Surface::Cobbles => 0.73,
                        Surface::Kerb if self.geometry_version >= 4 => 0.88,
                        Surface::Grass => 0.48,
                        _ => 1.,
                    };
                    mu *= match self.config.road {
                        RoadCondition::Dry => 1.,
                        RoadCondition::Wet => {
                            if ((station.rem_euclid(LENGTH) / 13.).floor() as i64) % 3 == 1 {
                                0.58
                            } else {
                                0.88
                            }
                        }
                        RoadCondition::Gravel => 0.58,
                        RoadCondition::Snow => 0.3,
                        RoadCondition::Ice => 0.17,
                    };
                    mu *= (1. - 0.08 * (tire_support / p.preload - 1.)).clamp(0.65, 1.15);
                    mu *= self.config.temperature_factor(mat, w.tread_c);
                    let limit = mu * tire_support;
                    // Staggered setup increases rear lateral capacity on the combined-slip ellipse.
                    let lateral_capacity = if n >= 2 {
                        match self.config.rear_grip {
                            RearGrip::Original => 1.,
                            RearGrip::Plus30 => 1.30,
                            RearGrip::Plus15 => 1.15,
                            RearGrip::Plus20 => 1.20,
                        }
                    } else {
                        1.0
                    };
                    // Preserve the rear stability margin and soften the drop
                    // in lateral grip at the asphalt-to-cobble transition.
                    let lateral_capacity =
                        if self.config.balanced_tyres && self.config.dry_pavement(mat) {
                            let surface_factor = if mat == Surface::Cobbles { 1.16 } else { 1. };
                            lateral_capacity * surface_factor * if n < 2 { 1.09 } else { 1.11 }
                        } else {
                            lateral_capacity
                        };
                    let magnitude = fx.hypot(fy / lateral_capacity);
                    w.grip_demand = magnitude / limit.max(1.);
                    if magnitude > limit && magnitude > 0. {
                        let k = limit / magnitude;
                        fx *= k;
                        fy *= k;
                        w.bristle = [
                            (fx - 120. * slip[0]) / 180000.,
                            (fy - 120. * slip[1] - w.camber * 1800.) / 160000.,
                        ];
                    }
                    // The spring carries the axial load. The suspension links
                    // carry the transverse part of the road normal, even as the
                    // chassis rolls. Approximate their resultant at the COM.
                    if self.config.coupled_wheels {
                        let normal = h.n * tire_support;
                        axial_support = normal.dot(&up);
                        forces.push((normal - up * axial_support, com));
                    }
                    // Near rest with a locked wheel: a bounded static impulse opposes patch motion.
                    if vx.abs() < 0.15 && vy.abs() < 0.15 && input.brake > 0.2 && input.gas == 0. {
                        let gravity = V::new(0., -G, 0.);
                        let mass = if self.config.coupled_wheels {
                            p.mass
                        } else {
                            p.mass - UNSPRUNG_MASS
                        };
                        fx = (-vx * mass / (4. * 0.04)
                            - gravity.dot(&t) * mass / 4.
                            - up.dot(&t) * (spring - axial_support))
                            .clamp(-limit, limit);
                        fy = (-vy * mass / (4. * 0.04)
                            - gravity.dot(&l) * mass / 4.
                            - up.dot(&l) * (spring - axial_support))
                            .clamp(-limit, limit);
                        let scale = (limit / fx.hypot(fy).max(limit)).min(1.);
                        fx *= scale;
                        fy *= scale;
                        w.bristle = [0.; 2];
                    }
                    w.slip_angle = vy.atan2(vx.abs().max(0.1));
                    let pneumatic = 0.085 * (1. - fx.hypot(fy) / limit.max(1.)).max(0.);
                    w.aligning = -fy * (p.trail + pneumatic);
                    // Suspension geometry supports a bounded fraction of longitudinal jacking.
                    let jacking = fx * (if n < 2 { p.anti_dive } else { p.anti_squat }) * 0.05;
                    forces.push((t * fx + l * fy + h.n * jacking, h.p));
                    torques += h.n * w.aligning;
                    if let Some(body) = self.colliders[h.collider]
                        .parent()
                        .filter(|h| self.bodies[*h].is_dynamic())
                    {
                        self.reactions.push((
                            body,
                            h.p,
                            -(t * fx + l * fy + h.n * tire_support),
                            -h.n * w.aligning,
                        ));
                    }
                    reaction[n] = fx * R;
                    w.force = [fx, fy, tire_support];
                    let heat = (fx * slip[0] + fy * slip[1]).abs();
                    w.tread_c += (heat / 14000.
                        - (w.tread_c - w.bulk_c) / 18.
                        - (w.tread_c - 20.) * (0.01 + vx.abs() * 0.001))
                        * dt;

                    w.bulk_c += ((w.tread_c - w.bulk_c) / 90. - (w.bulk_c - 20.) / 400.) * dt;
                }
            }
            if !w.contact {
                w.bristle = [0.; 2];
                w.slip_angle = 0.;
            }
            let support = if self.config.coupled_wheels {
                axial_support
            } else {
                tire_support
            };
            w.vertical_speed += (spring + WHEEL_MASS * G - support) / WHEEL_MASS * dt;
            w.length = (w.length + w.vertical_speed * dt).clamp(p.min_length - 0.03, p.max_length);
            if w.length >= p.max_length && w.vertical_speed > 0. {
                w.vertical_speed = 0.;
            }
            forces.push((up * spring, anchor));
        }
        self.state.wheels = assembly;
        self.rotations(input, reaction, dt);
        // Relative air velocity. Smooth compact wake from the physical lead car.
        let wake = self.lead.filter(|h| *h != self.chassis).map_or(1., |h| {
            let d = self.bodies[h].translation() - pose.translation.vector;
            let forward = tf::world_direction(&pose, V::x());
            let along = d.dot(&forward);
            1. - 0.35
                * (-(along - 9.).powi(2) / 100.).exp()
                * (-(d - forward * along).norm_squared() / 5.).exp()
        });
        let speed = velocity.norm();
        let air = 0.5 * 1.225 * speed * speed * wake;
        forces.push((-velocity * speed * (0.5 * 1.225 * p.drag_area * wake), com));
        let pitch_factor = (0.68 / pose.translation.y.max(0.3)).clamp(0.7, 1.3);
        for (x, area) in [(1.2, p.front_lift_area), (-1.2, p.rear_lift_area)] {
            forces.push((
                -up * air * area * pitch_factor,
                tf::world_point(&pose, V::new(x, 0., -0.1)),
            ));
        }
        if self.config.coupled_wheels {
            // Wheels travel with the body in its longitudinal/lateral plane.
            // Scale only the net in-plane force by sprung/total mass. Applying
            // the correction at the COM preserves the tyre moments and leaves
            // suspension-axis acceleration to the separate corner model.
            let force: V = forces.iter().map(|(f, _)| *f).sum();
            forces.push((
                (up * force.dot(&up) - force) * (UNSPRUNG_MASS / p.mass),
                com,
            ));
        }
        let body = &mut self.bodies[self.chassis];
        body.reset_forces(true);
        body.reset_torques(true);
        for (f, at) in forces {
            body.add_force_at_point(f, at, true);
        }
        body.add_torque(torques, true);
        self.state.alignment =
            -(self.state.wheels[0].aligning + self.state.wheels[1].aligning) * 0.5;
        let speed = velocity.norm();
        self.state.surface_cue = if speed < 0.2 {
            0.
        } else {
            self.state
                .wheels
                .iter()
                .map(|w| ((w.load - p.preload - WHEEL_MASS * G) * 0.004).clamp(-15., 15.))
                .sum::<f64>()
                .clamp(-48., 48.)
        };
    }
    fn swap_vehicle(&mut self, other: &mut VehicleContext) {
        std::mem::swap(&mut self.chassis, &mut other.body);
        std::mem::swap(&mut self.chassis_collider, &mut other.collider);
        std::mem::swap(&mut self.state, &mut other.state);
        std::mem::swap(&mut self.parameters, &mut other.parameters);
    }
    fn substep(&mut self, input: Input, dt: f64, _tick: u64) {
        self.assemble(input, dt);
        if let Some(mut lead) = self.lead_vehicle.take() {
            self.swap_vehicle(&mut lead);
            self.snapshot();
            let mut car = Car::new(self.track);
            car.s = self.nearest(V::from(self.state.position), 0.)[0];
            self.project(&mut car);
            let input = car.pilot();
            self.assemble(input, dt);
            self.swap_vehicle(&mut lead);
            self.lead_vehicle = Some(lead);
        }
        // Apply impulses after both tyre assemblies have read the frozen velocity state.
        for (body, point, force, torque) in self.reactions.drain(..) {
            self.bodies[body].apply_impulse_at_point(force * dt, point, true);
            self.bodies[body].apply_torque_impulse(torque * dt, true);
        }
        let params = IntegrationParameters {
            dt,
            num_solver_iterations: std::num::NonZeroUsize::new(8).unwrap(),
            max_ccd_substeps: 4,
            ..Default::default()
        };
        self.pipeline.step(
            &V::new(0., -G, 0.),
            &params,
            &mut self.islands,
            &mut self.broad,
            &mut self.narrow,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse,
            &mut self.multibody,
            &mut self.ccd,
            None,
            &(),
            &(),
        );
        // Rebuild from current bounds. Incremental updates made tyre raycasts
        // progressively more expensive over long drives on the circuit.
        self.queries.update(&self.colliders);
        self.state.substeps += 1;
        self.snapshot();
        if let Some(mut lead) = self.lead_vehicle.take() {
            self.swap_vehicle(&mut lead);
            self.snapshot();
            self.swap_vehicle(&mut lead);
            self.lead_vehicle = Some(lead);
        }
    }
    fn shift_allowed(&self, candidate: i8, speed: f64, automatic: bool) -> bool {
        let rpm = speed * gear_ratio(candidate) / R * 60. / std::f64::consts::TAU;
        candidate != self.state.gear
            && (candidate == 0
                || (rpm >= -100.
                    && rpm < 7000.
                    && (!automatic || candidate <= self.state.gear || rpm >= 1000.)))
    }
    fn rotations(&mut self, input: Input, reaction: [f64; 4], dt: f64) {
        // Reduce drive torque progressively between 10% and 30% driven slip.
        // Leave the clutch, brake and wheel speeds under the drivetrain solver.
        let mut throttle = input.gas;
        if self.config.coupled_wheels && self.state.gear > 0 {
            for w in &self.state.wheels[2..] {
                if w.contact_vx > 2. && w.load > 0. {
                    let spin = ((w.longitudinal_slip - 0.10) / 0.20).clamp(0., 1.);
                    let moving = ((w.contact_vx - 2.) / 3.).clamp(0., 1.);
                    throttle = throttle.min(input.gas * (1. - spin * moving));
                }
            }
        }
        let h = dt / self.config.rotational_steps as f64;
        for _ in 0..self.config.rotational_steps {
            let ratio = gear_ratio(self.state.gear);
            let avg = (self.state.wheels[2].omega + self.state.wheels[3].omega) * 0.5;
            let rpm = self.state.engine_omega * 60. / std::f64::consts::TAU;
            let shifting = self.config.coordinated_shifts && self.state.shift_seconds > 0.;
            // A longer torque interruption and a shorter progressive take-up separate the two cues.
            let take_up = if self.config.firm_shifts { 0.065 } else { 0.09 };
            let progress = (1. - self.state.shift_seconds / take_up).clamp(0., 1.);
            let engagement = progress * progress * (3. - 2. * progress);
            let mut torque = if rpm < 7000. {
                throttle * 270. * (1. - 0.25 * ((rpm - 4000.) / 4000.).powi(2)).max(0.)
            } else {
                0.
            };
            if shifting && ratio != 0. {
                // Bounded engine braking or throttle blip to approach the new shaft speed.
                let assisted = 1. - input.clutch.clamp(0., 1.);
                let target = (avg * ratio).clamp(90., 7000. * std::f64::consts::TAU / 60.);
                let matching = ((target - self.state.engine_omega) * IE / 0.09).clamp(-75., 180.);
                torque += assisted * (1. - engagement) * (matching - torque);
            }
            self.state.engine_drive_torque_nm = torque;
            const IDLE_OMEGA: f64 = 90.;
            let idle = ((IDLE_OMEGA - self.state.engine_omega) * 8.).clamp(0., 180.);
            self.state.engine_omega += (torque + idle - 0.03 * self.state.engine_omega) * h / IE;
            // Open the automatic clutch below idle when the driver lifts off.
            let below_idle = avg * ratio < IDLE_OMEGA;
            let coupling = if (!shifting && self.state.shift_seconds > 0.)
                || (input.gas <= 0. && below_idle)
            {
                0.
            } else {
                (1. - input.clutch.clamp(0., 1.))
                    * 420.
                    * (input.gas * 4. + avg.abs() / 10.).clamp(0., 1.)
            };
            let coupling = if shifting {
                coupling * engagement
            } else {
                coupling
            };
            let impulse = clutch_impulse(self.state.engine_omega, avg, ratio, coupling, h);
            self.state.clutch_torque = impulse / h;
            self.state.engine_omega -= impulse / IE;
            let lsd = if self.config.differential == Differential::Lsd {
                ((self.state.wheels[3].omega - self.state.wheels[2].omega) * 12.).clamp(-120., 120.)
            } else {
                0.
            };
            for n in 0..4 {
                let w = &mut self.state.wheels[n];
                let drive = if n >= 2 {
                    ratio * impulse / (2. * h) + if n == 2 { lsd } else { -lsd }
                } else {
                    0.
                };
                w.omega += (drive - reaction[n] - w.omega * 0.02) * h / IW;
                let mut service = 1800. * input.brake;
                if self.config.anti_lock_brakes && service > 0. && w.contact_vx.abs() > 1.5 {
                    // Limit the brake impulse, never force a wheel to spin up.
                    // Measure along each steered contact, including in reverse.
                    // Preserve lateral force as each front tyre builds slip
                    // angle. Let the rear take a little more braking demand.
                    let slip = if self.config.cornering_abs && n < 2 {
                        let corner = (w.slip_angle.abs() / 0.12).clamp(0., 1.);
                        0.085 - 0.069 * corner
                    } else if self.config.cornering_abs {
                        let target = 0.04 + 0.02 * (input.steer.abs() / 0.35).min(1.);
                        // Release some rear brake pressure as lateral slip
                        // builds instead of asking the sliding tyre for more.
                        if self.config.balanced_tyres {
                            let slide = ((w.slip_angle.abs() - 0.085) / 0.07).clamp(0., 1.);
                            target * (1. - 0.8 * slide)
                        } else {
                            target
                        }
                    } else if n < 2 {
                        0.085 - 0.04 * input.steer.abs()
                    } else {
                        0.04
                    };
                    let rolling = w.contact_vx.abs() * (1. - slip) / R;
                    let excess = w.omega * w.contact_vx.signum() - rolling;
                    service = service.min(excess.max(0.) * IW / h);
                }
                let brake = service
                    + if n >= 2 {
                        2200. * input.handbrake.clamp(0., 1.)
                    } else {
                        0.
                    };
                w.omega = brake_step(w.omega, brake, IW, h);
                w.spin += w.omega * h;
            }
            self.state.shaft_omega =
                ratio * (self.state.wheels[2].omega + self.state.wheels[3].omega) * 0.5;
            self.state.shift_seconds = (self.state.shift_seconds - h).max(0.);
        }
    }
    fn snapshot(&mut self) {
        let b = &self.bodies[self.chassis];
        self.state.position = (*b.translation()).into();
        let q = b.rotation().quaternion();
        self.state.orientation = [q.i, q.j, q.k, q.w];
        self.state.velocity = (*b.linvel()).into();
        self.state.angular_velocity = (*b.angvel()).into();
        self.state.objects = self
            .cones
            .iter()
            .copied()
            .chain(self.lead.into_iter())
            .map(|h| {
                let b = &self.bodies[h];
                let q = b.rotation().quaternion();
                ObjectState {
                    wheels: self
                        .lead_vehicle
                        .as_ref()
                        .filter(|v| v.body == h)
                        .map(|v| v.state.wheels),
                    position: (*b.translation()).into(),
                    orientation: [q.i, q.j, q.k, q.w],
                    velocity: (*b.linvel()).into(),
                    angular_velocity: (*b.angvel()).into(),
                }
            })
            .collect();
    }
    fn nearest(&self, p: V, around: f64) -> [f64; 2] {
        let step = LENGTH / geometry::STATIONS as f64;
        let mut best = (f64::INFINITY, 0., 0.);
        // Timing/projection is observational: never use this to constrain the body.
        for n in 0..geometry::STATIONS {
            let s = n as f64 * step;
            let (a, d) = self.centreline[n];
            let u = ((p - a).dot(&d) / d.norm_squared()).clamp(0., 1.);
            let near = a + d * u;
            let dist = (p.x - near.x).powi(2) + (p.z - near.z).powi(2);
            if dist < best.0 {
                let at = s + u * step;
                let forward = d.normalize();
                let right = V::new(-forward.z, 0., forward.x);
                best = (dist, at, (p - near).dot(&right));
            }
        }
        let mut s = best.1;
        if !self.track.open_lane() {
            s += ((around - s) / LENGTH).round() * LENGTH;
        }
        [s, best.2]
    }
    fn project(&self, car: &mut Car) {
        let [s, x] = self.nearest(V::from(self.state.position), car.s);
        car.s = s;
        car.x = x;
        let b = &self.bodies[self.chassis];
        let local = tf::vehicle(b.rotation().inverse() * b.linvel());
        car.speed = local.x;
        car.lateral = -local.y;
        car.rate = tf::vehicle(b.rotation().inverse() * b.angvel()).z;
        let forward = tf::world_direction(b.position(), V::x());
        car.yaw = wrap((-forward.x).atan2(forward.z) - direction(self.track, car.s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Simulator, Car) {
        (
            Simulator::new(Track::Proving, Config::default()),
            Car::new(Track::Proving),
        )
    }
    fn run(s: &mut Simulator, c: &mut Car, n: usize, i: Input) {
        for _ in 0..n {
            s.tick(c, i);
        }
    }
    #[test]
    fn auto_shift_uses_road_speed_and_load_after_clutch_reopens() {
        for (gas, expected) in [(1., 2), (0.1, 3)] {
            let mut sim = Simulator::new(Track::Proving, Config::default());
            let mut car = Car::new(Track::Proving);
            sim.state.gear = 2;
            for _ in 0..120 {
                car.speed = 60. / 3.6;
                sim.state.engine_omega = 7000. * std::f64::consts::TAU / 60.;
                sim.tick(
                    &mut car,
                    Input {
                        gas,
                        ..Default::default()
                    },
                );
            }
            assert_eq!(sim.state.gear, expected);
        }
    }
    #[test]
    fn second_gear_upshifts_under_load_without_hunting_on_lift() {
        let (mut sim, mut car) = setup();
        sim.state.gear = 2;
        // A brief flare from wheelspin is insufficient. Sustained high revs
        // at 70 km/h should select third without waiting for a throttle lift.
        for tick in 0..240 {
            car.speed = 70. / 3.6;
            sim.state.engine_omega =
                if tick < 30 { 6800. } else { 3600. } * std::f64::consts::TAU / 60.;
            let gas = if (30..100).contains(&tick) { 0. } else { 1. };
            sim.tick(
                &mut car,
                Input {
                    gas,
                    ..Default::default()
                },
            );
            assert_eq!(sim.state.gear, if tick < 29 { 2 } else { 3 });
        }
    }

    #[test]
    fn cold_grip_change_is_limited_to_dry_pavement() {
        let config = Config::default();
        let old = Config {
            cold_dry_grip: false,
            ..config
        };
        for mat in [Surface::Asphalt, Surface::Cobbles, Surface::Kerb] {
            assert_eq!(config.temperature_factor(mat, 20.), 0.96);
            assert_eq!(old.temperature_factor(mat, 20.), 0.90);
            for temp in [70., 100.] {
                assert_eq!(
                    config.temperature_factor(mat, temp),
                    old.temperature_factor(mat, temp)
                );
            }
        }
        for mat in [Surface::Ice, Surface::Grass, Surface::Object] {
            assert_eq!(config.temperature_factor(mat, 20.), 0.90);
        }
        for road in [
            RoadCondition::Wet,
            RoadCondition::Gravel,
            RoadCondition::Snow,
            RoadCondition::Ice,
        ] {
            assert_eq!(
                Config { road, ..config }.temperature_factor(Surface::Asphalt, 20.),
                0.90
            );
        }
    }

    #[test]
    fn recorded_shift_schedule_keeps_previous_thresholds() {
        let mut recorded = serde_json::to_value(Config::default()).unwrap();
        recorded.as_object_mut().unwrap().remove("lower_sport_com");
        let previous: Config = serde_json::from_value(recorded.clone()).unwrap();
        assert_eq!(previous.parameter_version(), 13);
        assert!(!previous.lower_sport_com);
        recorded.as_object_mut().unwrap().remove("cold_dry_grip");
        let previous: Config = serde_json::from_value(recorded.clone()).unwrap();
        assert_eq!(previous.parameter_version(), 12);
        assert!(!previous.cold_dry_grip);
        recorded.as_object_mut().unwrap().remove("balanced_tyres");
        let previous: Config = serde_json::from_value(recorded.clone()).unwrap();
        assert_eq!(previous.parameter_version(), 11);
        assert!(!previous.balanced_tyres);
        recorded.as_object_mut().unwrap().remove("cornering_abs");
        let previous: Config = serde_json::from_value(recorded.clone()).unwrap();
        assert_eq!(previous.parameter_version(), 10);
        assert!(!previous.cornering_abs);
        recorded.as_object_mut().unwrap().remove("coupled_wheels");
        recorded.as_object_mut().unwrap().remove("anti_lock_brakes");
        let previous: Config = serde_json::from_value(recorded.clone()).unwrap();
        assert_eq!(previous.parameter_version(), 8);
        assert!(!previous.anti_lock_brakes);
        recorded.as_object_mut().unwrap().remove("adaptive_shifts");
        let config: Config = serde_json::from_value(recorded).unwrap();
        assert_eq!(config.parameter_version(), 6);
        let mut sim = Simulator::new(Track::Proving, config);
        let mut car = Car::new(Track::Proving);
        sim.state.gear = 2;
        for _ in 0..60 {
            car.speed = 70. / 3.6;
            sim.state.engine_omega = 6800. * std::f64::consts::TAU / 60.;
            sim.tick(
                &mut car,
                Input {
                    gas: 1.,
                    ..Default::default()
                },
            );
        }
        assert_eq!(sim.state.gear, 2);
    }

    #[test]
    fn rejected_paddle_requests_keep_drive_engaged() {
        for (gear, shift, speed) in [(6, 1, 25.), (2, -1, 40.), (0, -1, 8.)] {
            let (mut sim, mut car) = setup();
            sim.state.gear = gear;
            car.speed = speed;
            sim.tick(
                &mut car,
                Input {
                    shift,
                    ..Default::default()
                },
            );
            assert_eq!(sim.state.gear, gear);
            assert_eq!(sim.state.shift_seconds, 0.);
        }
    }

    #[test]
    fn clutch_take_up_and_engine_matching_follow_the_selected_ratio() {
        for (gear, initial_ratio, gas, clutch) in [
            (3, 2, 0.2, 0.),
            (3, 2, 1., 0.),
            (2, 3, 0., 0.),
            (2, 3, 0., 1.),
        ] {
            let (mut sim, _) = setup();
            let wheel_speed = 45.;
            sim.state.gear = gear;
            sim.state.shift_seconds = sim.config.shift_duration();
            sim.state.engine_omega = wheel_speed * gear_ratio(initial_ratio);
            let initial = sim.state.engine_omega;
            let input = Input {
                gas,
                clutch,
                brake: if gear == 2 { 0.1 } else { 0. },
                ..Default::default()
            };
            for tick in 0..15 {
                for wheel in &mut sim.state.wheels {
                    wheel.omega = wheel_speed;
                }
                sim.rotations(input, [0.; 4], DT);
                if tick < 10 || clutch == 1. {
                    assert_eq!(sim.state.clutch_torque, 0.);
                }
                if tick == 9 && clutch == 0. {
                    assert_eq!(sim.state.engine_omega > initial, gear == 2);
                }
            }
            if clutch == 0. {
                assert!(sim.state.clutch_torque.abs() > 1. && sim.state.clutch_torque.abs() < 420.);
            }
        }
    }

    #[test]
    fn contact_queries_exclude_the_chassis_from_inside() {
        let (s, _) = setup();
        assert_eq!(s.bodies[s.chassis].colliders(), &[s.chassis_collider]);
        let hit = s.contact(Point3::new(0., 0.68, 0.), -V::y(), 2.).unwrap();
        assert!((hit.p.y - 0.05).abs() < 1e-8);
        assert!(hit.n.y > 0.999);
        assert_eq!(hit.velocity, V::zeros());
    }
    #[test]
    fn surface_velocity_includes_rotation_and_fixed_is_zero() {
        let p = Point3::new(2., 0., 0.);
        let fixed = RigidBodyBuilder::fixed().build();
        assert_eq!(surface_velocity(Some(&fixed), p), V::zeros());
        let b = RigidBodyBuilder::dynamic()
            .linvel(V::new(1., 0., 0.))
            .angvel(V::new(0., 2., 0.))
            .build();
        assert_eq!(surface_velocity(Some(&b), p), V::new(1., 0., -4.));
        let v = surface_velocity(Some(&b), p);
        assert_eq!((v - surface_velocity(Some(&b), p)).norm(), 0.);
    }
    #[test]
    fn impulse_limits_do_not_reverse_brakes_or_overshoot_clutch() {
        for w in [-100., -0.01, 0., 0.01, 100.] {
            let b = brake_step(w, 2000., IW, 1. / 960.);
            assert!(b.abs() <= w.abs());
            assert!(b * w >= 0.);
        }
        for ratio in [-12., 0., 12.] {
            let (e, w) = (300., -5.);
            let j = clutch_impulse(e, w, ratio, 1e9, 1. / 960.);
            let after = e - j / IE - ratio * (w + ratio * j / (2. * IW));
            if ratio != 0. {
                assert!(after.abs() < 1e-10);
            }
            assert!(clutch_impulse(e, w, ratio, 420., 1. / 960.).abs() <= 420. / 960.);
        }
    }
    #[test]
    fn settles_with_supported_weight_and_no_airborne_forces() {
        let (mut s, mut c) = setup();
        run(
            &mut s,
            &mut c,
            600,
            Input {
                brake: 1.,
                clutch: 1.,
                ..Default::default()
            },
        );
        let load: f64 = s.state.wheels.iter().map(|w| w.load).sum();
        eprintln!(
            "settled y={} load={} target={} vel={:?} wheels={:?}",
            s.state.position[1],
            load,
            s.parameters.mass * G,
            s.state.velocity,
            s.state.wheels.map(|w| (w.length, w.load))
        );
        assert!((load / (s.parameters.mass * G) - 1.).abs() < 0.02);
        s.bodies[s.chassis].set_translation(V::new(0., 5., 0.), true);
        s.snapshot();
        s.tick(&mut c, Input::default());
        assert!(
            s.state
                .wheels
                .iter()
                .all(|w| w.load == 0. && w.force == [0.; 3])
        );
    }
    #[test]
    fn brake_to_rest_and_deterministic_replay() {
        let (mut a, mut ca) = setup();
        let (mut b, mut cb) = setup();
        for tick in 0..1800 {
            let i = Input {
                gas: if tick < 600 { 0.6 } else { 0. },
                brake: if tick >= 600 { 1. } else { 0. },
                clutch: if tick >= 600 { 1. } else { 0. },
                ..Default::default()
            };
            let ea = a.tick(&mut ca, i);
            let eb = b.tick(&mut cb, i);
            assert_eq!(
                serde_json::to_string(&ca).unwrap(),
                serde_json::to_string(&cb).unwrap(),
                "first divergence at tick {tick}"
            );
            assert_eq!(ea, eb);
            if tick == 599 {
                eprintln!("at brake speed {} pos {:?}", ca.speed, a.state.position);
            }
        }
        let p = V::from(a.state.position);
        let q = a.bodies[a.chassis].rotation().to_owned();
        run(
            &mut a,
            &mut ca,
            1200,
            Input {
                brake: 1.,
                clutch: 1.,
                ..Default::default()
            },
        );
        eprintln!(
            "rest drift {} speed {}",
            (V::from(a.state.position) - p).norm(),
            ca.speed
        );
        assert!((V::from(a.state.position) - p).norm() < 0.05);
        assert!(q.angle_to(a.bodies[a.chassis].rotation()) < 0.5_f64.to_radians());
    }
}

#[cfg(test)]
mod qualification {
    use super::*;
    fn init(config: Config) -> (Simulator, Car) {
        let mut s = Simulator::new(Track::Proving, config);
        s.recover(40.);
        let mut c = Car::new(Track::Proving);
        c.s = 40.;
        for _ in 0..360 {
            s.tick(
                &mut c,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        (s, c)
    }
    fn launch(s: &mut Simulator, speed: f64) {
        let forward = tf::world_direction(s.bodies[s.chassis].position(), V::x());
        s.bodies[s.chassis].set_linvel(forward * speed, true);
        for w in &mut s.state.wheels {
            w.omega = speed / R;
            w.bristle = [0.; 2];
        }
    }
    #[test]
    fn cobbles_reach_the_tyre_footprint_and_suspension() {
        let response = |version| {
            let track = Track::Proving;
            let mut s = Simulator::with_geometry(track, Config::default(), version);
            let mut c = Car::new(track);
            s.recover(135.);
            for _ in 0..360 {
                s.tick(
                    &mut c,
                    Input {
                        brake: 1.,
                        clutch: 1.,
                        ..Default::default()
                    },
                );
            }
            launch(&mut s, 12.);
            let mut loads = vec![];
            let mut lengths = vec![];
            for _ in 0..120 {
                s.tick(
                    &mut c,
                    Input {
                        clutch: 1.,
                        ..Default::default()
                    },
                );
                let w = &s.state.wheels[0];
                assert_eq!(w.material, Some(Surface::Cobbles));
                loads.push(w.load);
                lengths.push(w.length);
            }
            let span = |v: &[f64]| {
                v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                    - v.iter().copied().fold(f64::INFINITY, f64::min)
            };
            (span(&loads[30..]), span(&lengths[30..]))
        };
        let flat = response(2);
        let stones = response(GEOMETRY_VERSION);
        eprintln!("flat vs cobble (load N, suspension m) {flat:?} {stones:?}");
        assert!(stones.0 > flat.0 + 100. && stones.1 > flat.1 + 0.0002);
    }
    #[test]
    fn mirrored_turns_follow_geometric_radius_at_ten_kmh() {
        let mut results = vec![];
        for sign in [-1., 1.] {
            let (mut s, mut c) = init(Config::default());
            let target = 10. / 3.6;
            launch(&mut s, target);
            let steer = sign * (2.6_f64 / 32.).atan() / 0.48;
            let mut radius = 0.;
            let mut count = 0;
            for tick in 0..600 {
                let speed = c.speed;
                s.tick(
                    &mut c,
                    Input {
                        steer,
                        gas: ((target - speed) * 0.3).clamp(0., 0.4),
                        brake: ((speed - target) * 0.3).clamp(0., 1.),
                        ..Default::default()
                    },
                );
                if tick > 360 {
                    radius += c.speed / c.rate.abs();
                    count += 1;
                }
            }
            radius /= count as f64;
            eprintln!(
                "steer {sign} radius {radius} speed {} rate {}",
                c.speed, c.rate
            );
            assert!((radius / 32. - 1.).abs() < 0.05, "radius {radius}");
            results.push(radius);
        }
        assert!((results[0] / results[1] - 1.).abs() < 0.03);
    }
    #[test]
    fn straight_braking_keeps_toe_symmetric_under_compression() {
        let (mut sim, mut car) = init(Config::default());
        launch(&mut sim, 20.);
        for _ in 0..90 {
            sim.tick(
                &mut car,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        let wheels = &sim.state.wheels;
        assert!(wheels[0].length < 0.28);
        assert!((wheels[0].steer + wheels[1].steer).abs() < 1e-5);
        assert!(car.x.abs() < 0.01);
    }

    #[test]
    fn rear_slip_reduces_power_only_on_loaded_driven_wheels() {
        let (mut sim, _) = init(Config::default());
        let gas = Input {
            gas: 1.,
            ..Default::default()
        };
        for (corner, load, slip, cut) in [
            (0, 3000., 0.4, false),
            (2, 0., 0.4, false),
            (3, 3000., 0.05, false),
            (2, 3000., 0.4, true),
        ] {
            sim.state = VehicleState::default();
            let w = &mut sim.state.wheels[corner];
            w.load = load;
            w.contact_vx = 12.;
            w.longitudinal_slip = slip;
            sim.rotations(gas, [0.; 4], SUB_DT);
            assert_eq!(sim.state.engine_drive_torque_nm == 0., cut);
        }
    }

    #[test]
    fn keyboard_corners_accelerate_on_power_and_tighten_under_braking() {
        for kmh in [60., 80.] {
            let speed = kmh / 3.6;
            let turn = |gas, brake| {
                let (mut sim, mut car) = init(Config::default());
                launch(&mut sim, speed);
                car.speed = speed;
                sim.state.gear = if kmh < 70. { 2 } else { 3 };
                sim.state.engine_omega = speed / R * gear_ratio(sim.state.gear);
                let mut distance = 0.;
                for _ in 0..90 {
                    let steer = keyboard_steer(1., car.speed, brake);
                    sim.tick(
                        &mut car,
                        Input {
                            gas,
                            brake,
                            steer,
                            ..Default::default()
                        },
                    );
                    distance += car.speed.hypot(car.lateral) * DT;
                }
                (car.speed, car.yaw / distance)
            };
            let (exit, powered) = turn(1., 0.);
            let (_, coasting) = turn(0., 0.);
            let (slower, braking) = turn(0., 1.);
            assert!(exit > speed + 0.5 && powered > 0.015);
            assert!(slower < speed - 2.5 && braking > coasting * 1.08);
        }
    }

    #[test]
    fn dry_alpine_cobbles_hold_the_line_without_rear_breakaway() {
        let t = Track::Circuit;
        // Approximate the recorded right-hand bend entry with the car
        // already moving outwards at 1.27 m/s. Hold right, lift, then brake.
        let mut sim = Simulator::new(t, Config::default());
        let mut car = Car::new(t);
        car.s = 121.6;
        car.speed = 71. / 3.6;
        sim.recover(car.s);
        let b = &mut sim.bodies[sim.chassis];
        let at = geometry::vertex(t, car.s, -1.65, spawn_height(t, car.s));
        b.set_translation(V::from(at), true);
        b.set_linvel(
            tf::world_direction(b.position(), V::new(car.speed, 1.27, 0.)),
            true,
        );
        b.set_angvel(-V::y() * 0.38, true);
        sim.state.gear = 3;
        sim.state.engine_omega = car.speed / R * gear_ratio(3);
        for w in &mut sim.state.wheels {
            w.omega = car.speed / R;
        }
        let mut peak = 0f64;
        for tick in 0..220 {
            let brake = if (157..211).contains(&tick) { 1. } else { 0. };
            let steer = keyboard_steer(1., car.speed, brake);
            sim.tick(
                &mut car,
                Input {
                    gas: if tick < 120 { 1. } else { 0. },
                    steer,
                    brake,
                    ..Default::default()
                },
            );
            for w in &sim.state.wheels[2..] {
                peak = peak.max(w.slip_angle.abs());
            }
        }
        assert!(
            car.x.abs() < 5. && car.yaw.abs() < 0.15,
            "x={} yaw={}",
            car.x,
            car.yaw
        );
        assert!(
            peak.to_degrees() < 10.,
            "rear slip {} degrees",
            peak.to_degrees()
        );
    }

    #[test]
    fn full_braking_preserves_steering_and_stopping_distance() {
        let speed = 80. / 3.6;
        for (steer, coupled_wheels) in [(-1., true), (0., true), (1., true), (0., false)] {
            let (mut sim, mut car) = init(Config {
                coupled_wheels,
                ..Default::default()
            });
            launch(&mut sim, speed);
            sim.state.gear = 3;
            sim.state.engine_omega = speed / R * gear_ratio(3);
            let braking = Input {
                brake: 1.,
                steer,
                ..Default::default()
            };
            for _ in 0..90 {
                sim.tick(&mut car, braking);
                assert!(sim.state.wheels[..2].iter().all(|w| w.omega > 0.));
            }
            assert!(car.speed < speed - 3.);
            if steer != 0. {
                assert!(car.x * steer > 1. && car.yaw * steer > 0.15);
            } else {
                for _ in 0..270 {
                    sim.tick(&mut car, braking);
                }
                // Require at least 0.8 g mean deceleration with cold tyres.
                // Keep the original ABS-only stopping bound for older tapes.
                let max_distance = if coupled_wheels {
                    speed.powi(2) / (2. * 0.8 * G)
                } else {
                    27.
                };
                assert!(car.speed.abs() < 0.1 && car.s - 40. < max_distance);
            }
        }
    }

    #[test]
    fn anti_lock_brakes_work_in_reverse_and_leave_handbrake_independent() {
        let (mut sim, mut car) = init(Config::default());
        launch(&mut sim, -10.);
        let braking = Input {
            brake: 1.,
            clutch: 1.,
            ..Default::default()
        };
        for _ in 0..30 {
            sim.tick(&mut car, braking);
        }
        assert!(car.speed > -9. && car.speed < -5.);
        assert!(sim.state.wheels.iter().all(|w| w.omega < -1.));
        for _ in 0..20 {
            sim.tick(
                &mut car,
                Input {
                    handbrake: 1.,
                    ..braking
                },
            );
        }
        assert!(sim.state.wheels[..2].iter().all(|w| w.omega < -1.));
        assert!(sim.state.wheels[2..].iter().all(|w| w.omega.abs() < 0.1));
    }

    fn stop(config: Config) -> (f64, f64) {
        let (mut s, mut c) = init(config);
        launch(&mut s, 15.);
        let start = V::from(s.state.position);
        let mut peak = 0_f64;
        for _ in 0..1200 {
            s.tick(
                &mut c,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
            peak = peak.max(
                s.state
                    .wheels
                    .iter()
                    .map(|w| (w.length - 0.3).abs())
                    .fold(0., f64::max),
            );
        }
        ((V::from(s.state.position) - start).norm(), peak)
    }
    #[test]
    fn chassis_and_rotation_integration_converge() {
        let base = stop(Config::default());
        for config in [
            Config {
                chassis_hz: 480,
                ..Default::default()
            },
            Config {
                rotational_steps: 8,
                ..Default::default()
            },
        ] {
            let candidate = stop(config);
            eprintln!(
                "integration {}Hz/{}x base {base:?} candidate {candidate:?}",
                config.chassis_hz, config.rotational_steps
            );
            assert!((candidate.0 / base.0 - 1.).abs() < 0.02);
            assert!((candidate.1 / base.1 - 1.).abs() < 0.05);
        }
    }
    #[test]
    fn reverse_and_split_grip_are_finite_and_heat_is_generated() {
        let (mut s, mut c) = init(Config {
            road: RoadCondition::Ice,
            differential: Differential::Lsd,
            ..Default::default()
        });
        s.state.gear = -1;
        c.manual = true;
        for _ in 0..600 {
            s.tick(
                &mut c,
                Input {
                    gas: 0.6,
                    steer: 0.1,
                    ..Default::default()
                },
            );
        }
        assert!(c.speed < -0.5, "reverse {}", c.speed);
        assert!(
            s.state
                .wheels
                .iter()
                .all(|w| w.tread_c.is_finite() && w.load >= 0.)
        );
        assert!(s.state.wheels.iter().any(|w| w.tread_c > 20.01));
    }
}

#[cfg(test)]
mod world_tests {
    use super::*;
    #[test]
    fn diagonals_station_boundaries_and_closed_seam_have_continuous_normals() {
        let s = Simulator::new(Track::Circuit, Config::default());
        for at in [
            0., 0.00001, 0.24999, 0.25, 0.25001, 0.49999, 0.5, 0.50001, 119.99999, 120., 479.99999,
            480.,
        ] {
            let p = geometry::vertex(Track::Circuit, at, 0.4, 2.);
            let h = s.contact(Point3::from(p), -V::y(), 3.).unwrap();
            assert!((h.p.y - 0.05).abs() < 1e-8, "station {at}");
            assert!(h.n.dot(&V::y()) > 0.999999);
        }
        // Kerb lips are intentionally preserved, including their vertical faces.
        for (x, y) in [(2.6, 0.05), (2.8, 0.058)] {
            let p = geometry::vertex(Track::Circuit, 260., x, 2.);
            let h = s.contact(Point3::from(p), -V::y(), 3.).unwrap();
            assert!((h.p.y - y).abs() < 0.001);
        }
    }
    #[test]
    fn driving_through_a_slalom_cone_moves_it_downtrack() {
        let mut sim = Simulator::new(Track::Proving, Config::default());
        let cone = sim.cones[0];
        let start = *sim.bodies[cone].translation();
        let chassis = &mut sim.bodies[sim.chassis];
        chassis.set_translation(V::new(start.x, 0.73, start.z - 5.), true);
        chassis.set_linvel(V::z() * 8., true);
        let mut car = Car::new(Track::Proving);
        for _ in 0..120 {
            sim.tick(
                &mut car,
                Input {
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        assert!(sim.bodies[cone].translation().z > start.z + 0.5);
    }
    #[test]
    fn fallen_slalom_cone_settles_on_the_grass() {
        let track = Track::Circuit;
        let mut sim = Simulator::new(track, Config::default());
        let cone = sim.cones[0];
        let body = &mut sim.bodies[cone];
        body.set_translation(V::from(geometry::vertex(track, 185., -10., 0.4)), true);
        body.set_rotation(UnitQuaternion::from_axis_angle(&V::z_axis(), 1.3), true);
        body.set_angvel(V::new(8., 2., 0.), true);
        body.set_linvel(V::new(0., 0., 2.), true);
        let mut car = Car::new(track);
        for _ in 0..10 * crate::HZ {
            sim.tick(&mut car, Input::default());
        }
        let body = &sim.bodies[cone];
        assert!(
            body.is_sleeping(),
            "after 10 s: {:.3} rad/s, {:.3} m/s",
            body.angvel().norm(),
            body.linvel().norm()
        );
    }

    #[test]
    fn roadside_braking_boards_stop_the_chassis_on_both_verges() {
        let track = Track::Proving;
        for board in geometry::braking_boards(track).take(2) {
            let mut sim = Simulator::new(track, Config::default());
            let mut car = Car::new(track);
            let forward = UnitQuaternion::from_axis_angle(&V::y_axis(), board.yaw) * V::z();
            let post = V::from(board.post);
            let chassis = &mut sim.bodies[sim.chassis];
            chassis.set_translation(post - forward * 5., true);
            chassis.set_linvel(forward * 20., true);
            for _ in 0..60 {
                sim.tick(&mut car, Input::default());
                assert!((sim.bodies[sim.chassis].translation() - post).dot(&forward) < 0.);
            }
        }
    }

    #[test]
    fn tree_trunks_stop_the_chassis_only_in_the_new_world() {
        let t = Track::Proving;
        let tree = crate::scenery::forest(t)
            .into_iter()
            .find(|tree| tree.base[0].abs() > 55.)
            .unwrap();
        for version in [4, 5] {
            let mut sim = Simulator::with_geometry(t, Config::default(), version);
            let mut car = Car::new(t);
            let [x, _, z] = tree.base;
            let body = &mut sim.bodies[sim.chassis];
            body.set_translation(V::new(x - 4., 0.65, z), true);
            body.set_linvel(V::new(13., 0., 0.), true);
            for _ in 0..55 {
                sim.tick(&mut car, Input::default());
            }
            assert_eq!(sim.bodies[sim.chassis].translation().x < x, version == 5);
        }
    }

    #[test]
    fn garage_stops_chassis_at_closed_shutters() {
        let track = Track::Proving;
        let mut sim = Simulator::new(track, Config::default());
        let mut car = Car::new(track);
        let (origin, yaw) = geometry::garage_pose(track);
        let front = UnitQuaternion::from_axis_angle(&V::y_axis(), yaw) * V::z();
        let start = V::from(origin) + front * 5. + V::y() * 1.15;
        let chassis = &mut sim.bodies[sim.chassis];
        chassis.set_translation(start, true);
        chassis.set_linvel(-front * 15., true);
        for _ in 0..60 {
            sim.tick(&mut car, Input::default());
            let distance = (sim.bodies[sim.chassis].translation() - V::from(origin)).dot(&front);
            assert!(
                distance > 2.81,
                "chassis crossed garage shutters at {distance}"
            );
        }
    }

    #[test]
    fn alpine_fast_glancing_impact_stays_upright() {
        let (car, _) = alpine_glancing_impact(25.4, 0.060, V::new(0.956, 0., 25.39), 1.);
        assert!(car.s > 80. && car.x.abs() < 5.5);
    }

    #[test]
    fn alpine_keyboard_correction_at_70_kmh_stays_upright() {
        let speed = 70. / 3.6;
        let angle = 2f64.to_radians();
        let (car, up) = alpine_glancing_impact(
            speed,
            angle,
            V::new(speed * angle.sin(), 0., speed * angle.cos()),
            keyboard_steer(1., speed, 0.),
        );
        assert!(car.s > 80. && up > 0.95, "s={} up={up}", car.s);
    }

    fn alpine_glancing_impact(speed: f64, angle: f64, velocity: V, steer: f64) -> (Car, f64) {
        let t = Track::Circuit;
        let mut sim = Simulator::new(t, Config::default());
        // Approximate the approach to the first left rail with
        // right steering already applied and the rear sliding out.
        let mut car = Car::new(t);
        car.s = 28.89;
        car.speed = speed;
        let body = &mut sim.bodies[sim.chassis];
        body.set_position(
            Pose::from_parts(
                V::new(4.496, 0.715, 31.319).into(),
                UnitQuaternion::from_axis_angle(&V::y_axis(), std::f64::consts::PI + angle),
            ),
            true,
        );
        body.set_linvel(velocity, true);
        body.set_angvel(V::new(-0.04, -1.278, -0.163), true);
        sim.state.gear = 2;
        sim.state.engine_omega = 700.;
        for w in &mut sim.state.wheels {
            w.omega = car.speed / R;
        }
        let mut height: f64 = 0.;
        let mut up: f64 = 1.;
        for tick in 0..370 {
            sim.tick(
                &mut car,
                Input {
                    gas: 1.,
                    steer: if tick < 62 { steer } else { 0. },
                    ..Default::default()
                },
            );
            height = height.max(sim.state.position[1]);
            up = up.min(
                sim.bodies[sim.chassis]
                    .rotation()
                    .transform_vector(&V::y())
                    .y,
            );
        }
        assert!(height < 1.2 && up > 0.7, "height={height} up={up}");
        (car, up)
    }

    #[test]
    fn alpine_nose_first_impact_releases_in_reverse() {
        let t = Track::Circuit;
        let mut sim = Simulator::new(t, Config::default());
        let mut car = Car::new(t);
        let station = 336.65;
        sim.recover(station);
        let at = geometry::vertex(t, station, -3., spawn_height(t, station));
        let heading = direction(t, station) - 1.78;
        let body = &mut sim.bodies[sim.chassis];
        body.set_position(
            Pose::from_parts(
                V::from(at).into(),
                UnitQuaternion::from_axis_angle(&V::y_axis(), std::f64::consts::PI - heading),
            ),
            true,
        );
        body.set_linvel(V::new(-heading.sin(), 0., heading.cos()) * 6., true);
        for _ in 0..240 {
            sim.tick(
                &mut car,
                Input {
                    gas: 1.,
                    steer: 1.,
                    ..Default::default()
                },
            );
        }
        assert!(car.x < -3.5 && car.x > -5.5);
        for _ in 0..240 {
            sim.tick(
                &mut car,
                Input {
                    gas: 0.45,
                    reverse: true,
                    ..Default::default()
                },
            );
        }
        assert!(
            car.x > -2. && car.speed < -1.,
            "x={} speed={}",
            car.x,
            car.speed
        );
    }

    #[test]
    fn automatic_direction_change_brakes_before_reversing() {
        let t = Track::Circuit;
        let mut sim = Simulator::new(t, Config::default());
        let mut car = Car::new(t);
        let forward = Input {
            gas: 0.6,
            ..Default::default()
        };
        let reverse = Input {
            reverse: true,
            gas: 0.45,
            ..Default::default()
        };
        for _ in 0..120 {
            sim.tick(&mut car, forward);
        }
        assert!(car.speed > 1.);
        sim.tick(&mut car, reverse);
        assert!(sim.state.gear > 0);
        for _ in 0..300 {
            sim.tick(&mut car, reverse);
        }
        assert!(sim.state.gear == -1 && car.speed < -1.);
        for _ in 0..420 {
            sim.tick(&mut car, forward);
        }
        assert!(!car.manual && sim.state.gear > 0 && car.speed > 1.);
    }

    #[test]
    fn alpine_car_restarts_after_braking_against_each_rail() {
        let t = Track::Circuit;
        for station in [55., 200., 320.] {
            let side = geometry::rail_side(station);
            let mut sim = Simulator::new(t, Config::default());
            let mut car = Car::new(t);
            sim.recover(station);
            let offset = geometry::rail_offsets(t, GEOMETRY_VERSION)[0];
            let at = geometry::vertex(t, station, side * (offset - 1.2), spawn_height(t, station));
            sim.bodies[sim.chassis].set_translation(V::from(at), true);
            let mut drive = |car: &mut Car, ticks, gas, steer, brake| {
                for _ in 0..ticks {
                    sim.tick(
                        car,
                        Input {
                            gas,
                            steer,
                            brake,
                            ..Default::default()
                        },
                    );
                }
            };
            drive(&mut car, 200, 0.6, side, 0.);
            drive(&mut car, 180, 0., 0., 1.);
            assert!(car.speed.abs() < 0.1 && side * car.x > offset - 1.1);
            let stopped = (car.s, car.x);
            drive(&mut car, 240, 1., -side, 0.);
            assert!(
                car.s > stopped.0 + 1. && side * (stopped.1 - car.x) > 0.5,
                "Failed to pull away at {station}: s={} x={}",
                car.s,
                car.x
            );
        }
    }

    #[test]
    fn alpine_car_can_steer_off_left_rail() {
        let t = Track::Circuit;
        let mut sim = Simulator::new(t, Config::default());
        let mut car = Car::new(t);
        car.s = 55.;
        sim.recover(car.s);
        let at = geometry::vertex(t, car.s, -5.08, spawn_height(t, car.s));
        let h = direction(t, car.s);
        let body = &mut sim.bodies[sim.chassis];
        body.set_translation(V::from(at), true);
        body.set_linvel(
            V::new(h.cos() - 4. * h.sin(), 0., h.sin() + 4. * h.cos()),
            true,
        );
        for _ in 0..180 {
            sim.tick(
                &mut car,
                Input {
                    gas: 0.45,
                    steer: 0.35,
                    ..Default::default()
                },
            );
        }
        assert!(car.s > 58. && car.x > -5., "s={} x={}", car.s, car.x);
    }

    #[test]
    fn direct_and_glancing_rail_impacts_do_not_tunnel() {
        for tangent in [0., 10.] {
            let mut s = Simulator::new(Track::Proving, Config::default());
            let mut c = Car::new(Track::Proving);
            c.s = 200.;
            s.bodies[s.chassis].set_translation(V::new(-6., 0.68, 200.), true);
            s.bodies[s.chassis].set_linvel(V::new(-20., 0., tangent), true);
            for _ in 0..60 {
                s.tick(
                    &mut c,
                    Input {
                        clutch: 1.,
                        ..Default::default()
                    },
                );
            }
            assert!(
                s.state.position[0] > -8.,
                "rail tunneled {:?}",
                s.state.position
            );
        }
    }
    #[test]
    fn banked_road_holds_on_brake_and_releases_downhill() {
        let mut s = Simulator::new(Track::Proving, Config::default());
        let mut c = Car::new(Track::Proving);
        c.s = 40.;
        let bank = UnitQuaternion::from_axis_angle(&V::z_axis(), 10_f64.to_radians());
        let pose = Pose::from_parts(V::new(0., 2.8, 40.).into(), bank);
        s.colliders.insert(
            ColliderBuilder::cuboid(30., 0.2, 30.)
                .position(pose)
                .build(),
        );
        s.queries.update(&s.colliders);
        let orientation = bank * s.bodies[s.chassis].rotation();
        s.bodies[s.chassis].set_position(
            Pose::from_parts(V::new(0., 3.68, 40.).into(), orientation),
            true,
        );
        for _ in 0..600 {
            s.tick(
                &mut c,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        let start = V::from(s.state.position);
        for _ in 0..1200 {
            s.tick(
                &mut c,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        eprintln!(
            "slope hold drift {}",
            (V::from(s.state.position) - start).norm()
        );
        assert!((V::from(s.state.position) - start).norm() < 0.05);
        for _ in 0..240 {
            s.tick(
                &mut c,
                Input {
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        assert!((V::from(s.state.position) - start).norm() > 0.1);
    }
    #[test]
    fn two_dynamic_chassis_share_one_world_and_exchange_impulse() {
        let mut s = Simulator::new(
            Track::Proving,
            Config {
                lead_car: true,
                ..Default::default()
            },
        );
        let mut c = Car::new(Track::Proving);
        let lead = s.lead.unwrap();
        assert!(s.bodies[lead].is_dynamic());
        assert_eq!(s.bodies[lead].colliders().len(), 1);
        s.recover(16.);
        c.s = 16.;
        s.bodies[s.chassis].set_linvel(V::new(0., 0., 25.), true);
        for w in &mut s.state.wheels {
            w.omega = 25. / R;
        }
        for _ in 0..120 {
            s.tick(
                &mut c,
                Input {
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        assert!(s.bodies[lead].linvel().z > 3.);
        assert!(s.state.position[2] < s.bodies[lead].translation().z);
        assert_eq!(s.state.substeps, 240);
    }
}

#[cfg(test)]
mod handling_tests {
    use super::*;
    #[test]
    fn releasing_brake_at_rest_waits_for_throttle() {
        let mut sim = Simulator::new(Track::Proving, Config::default());
        let mut car = Car::new(Track::Proving);
        let launch = Input {
            gas: 0.6,
            ..Default::default()
        };
        for _ in 0..360 {
            sim.tick(&mut car, launch);
        }
        assert!(car.speed > 1.);
        for _ in 0..480 {
            sim.tick(
                &mut car,
                Input {
                    brake: 1.,
                    ..Default::default()
                },
            );
        }
        for _ in 0..1560 {
            sim.tick(&mut car, Input::default());
            assert!(car.speed.abs() * 3.6 < 0.1);
        }
        for _ in 0..360 {
            sim.tick(&mut car, launch);
        }
        assert!(car.speed > 1.);
    }

    fn settled(config: Config, s: f64) -> (Simulator, Car) {
        let mut sim = Simulator::new(Track::Proving, config);
        sim.recover(s);
        let mut car = Car::new(Track::Proving);
        car.s = s;
        for _ in 0..600 {
            sim.tick(
                &mut car,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        (sim, car)
    }
    #[test]
    fn bump_response_decays_and_braking_transfers_load_forward() {
        let (mut s, mut c) = settled(Config::default(), 40.);
        let p = *s.bodies[s.chassis].translation();
        s.bodies[s.chassis].set_translation(p + V::y() * 0.1, true);
        let mut early = 0_f64;
        let mut late = 0_f64;
        for tick in 0..600 {
            s.tick(
                &mut c,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
            let error = (s.state.position[1] - p.y).abs();
            if tick < 120 {
                early = early.max(error);
            }
            if tick > 480 {
                late = late.max(error);
            }
        }
        assert!(late < early * 0.1, "bump did not decay {early} -> {late}");
        let forward = tf::world_direction(s.bodies[s.chassis].position(), V::x());
        s.bodies[s.chassis].set_linvel(forward * 15., true);
        for w in &mut s.state.wheels {
            w.omega = 15. / R;
        }
        for _ in 0..60 {
            s.tick(
                &mut c,
                Input {
                    brake: 0.6,
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        let w = s.state.wheels;
        assert!(
            w[0].load + w[1].load > w[2].load + w[3].load,
            "braking load transfer reversed"
        );
    }
    #[test]
    fn lsd_reduces_split_grip_wheel_speed_difference() {
        let mut differences = vec![];
        for differential in [Differential::Open, Differential::Lsd] {
            let (mut s, mut c) = settled(
                Config {
                    differential,
                    ..Default::default()
                },
                385.,
            );
            for _ in 0..180 {
                s.tick(
                    &mut c,
                    Input {
                        gas: 0.8,
                        ..Default::default()
                    },
                );
            }
            let difference = (s.state.wheels[2].omega - s.state.wheels[3].omega).abs();
            eprintln!("{differential:?} split-grip spin difference {difference}");
            differences.push(difference);
        }
        assert!(differences[1] < differences[0]);
    }
    #[test]
    fn performance_two_car_tick_p99() {
        let mut s = Simulator::new(
            Track::Circuit,
            Config {
                lead_car: true,
                ..Default::default()
            },
        );
        let mut c = Car::new(Track::Circuit);
        let mut times = vec![];
        for tick in 0..600 {
            let i = c.pilot();
            let start = std::time::Instant::now();
            s.tick(&mut c, i);
            if tick > 120 {
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
        }
        times.sort_by(f64::total_cmp);
        let p99 = times[times.len() * 99 / 100];
        eprintln!("two-car tick p99 {p99:.3} ms");
        // Debug builds deliberately retain checks; the budget is an optimized host measurement.
        if !cfg!(debug_assertions) {
            assert!(p99 < 4., "p99 {p99} ms exceeds 4 ms");
        }
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;

    #[test]
    fn main_substep_counter_is_independent_of_lead_car_and_recovery() {
        for lead_car in [false, true] {
            for chassis_hz in [240, 480] {
                let mut sim = Simulator::new(
                    Track::Proving,
                    Config {
                        lead_car,
                        chassis_hz,
                        ..Default::default()
                    },
                );
                let mut car = Car::new(Track::Proving);
                for tick in 1..=4 {
                    sim.tick(&mut car, Input::default());
                    assert_eq!(sim.state.substeps, tick * u64::from(chassis_hz / 120));
                }
                let before = sim.state.substeps;
                sim.recover(80.);
                assert_eq!(
                    sim.state.substeps, before,
                    "recovery must not rewind the clock"
                );
                sim.tick(&mut car, Input::default());
                assert_eq!(sim.state.substeps, before + u64::from(chassis_hz / 120));
            }
        }
    }

    #[test]
    fn projection_accepts_large_displacements_and_unwraps_both_directions() {
        let mut sim = Simulator::new(Track::Proving, Config::default());
        let mut car = Car::new(Track::Proving);
        sim.bodies[sim.chassis].set_translation(
            V::from(geometry::vertex(Track::Proving, 80., 0., 0.68)),
            true,
        );
        sim.snapshot();
        sim.project(&mut car);
        assert!(
            (car.s - 80.).abs() < 1e-9,
            "large movement stalled at {}",
            car.s
        );
        for station in [0., LENGTH * 0.25, LENGTH * 0.75, LENGTH] {
            let [projected, _] = sim.nearest(
                V::from(geometry::vertex(Track::Proving, station, 0., 0.)),
                0.,
            );
            assert!((projected - station).abs() < 1e-9);
        }
        let mut sim = Simulator::new(Track::Circuit, Config::default());
        let mut car = Car::new(Track::Circuit);
        car.s = LENGTH - 0.1;
        sim.bodies[sim.chassis].set_translation(
            V::from(geometry::vertex(Track::Circuit, 0.1, 0., 0.68)),
            true,
        );
        sim.snapshot();
        sim.project(&mut car);
        assert!((car.s - (LENGTH + 0.1)).abs() < 0.002);
        sim.bodies[sim.chassis].set_translation(
            V::from(geometry::vertex(Track::Circuit, LENGTH - 0.1, 0., 0.68)),
            true,
        );
        sim.snapshot();
        sim.project(&mut car);
        assert!((car.s - (LENGTH - 0.1)).abs() < 0.002);
        sim.recover(2. * LENGTH + 100.);
        sim.tick(
            &mut car,
            Input {
                brake: 1.,
                clutch: 1.,
                ..Default::default()
            },
        );
        assert!(
            (car.s - (2. * LENGTH + 100.)).abs() < 0.002,
            "recovery lost its lap winding: {}",
            car.s
        );
    }

    #[test]
    fn garage_tyres_meet_the_asphalt_before_and_after_settling() {
        for track in [Track::Circuit, Track::Proving, Track::Handling] {
            let mut sim = Simulator::new(track, Config::default());
            let mut car = Car::new(track);
            for tick in 0..=360 {
                if tick == 0 || tick == 360 {
                    let pose = sim.bodies[sim.chassis].position();
                    for (anchor, wheel) in ANCHORS.iter().zip(sim.state.wheels) {
                        let hub = tf::world_point(pose, V::from(*anchor) - V::z() * wheel.length);
                        let surface = sim.contact(hub, -V::y(), R + 0.1).unwrap();
                        assert_eq!(surface.collider, sim.road);
                        let tread_y = hub.y - wheel.rolling_radius_visual;
                        assert!(
                            (tread_y - surface.p.y).abs() < 0.001,
                            "tick {tick}: tread y={tread_y}"
                        );
                    }
                }
                sim.tick(&mut car, Input::default());
            }
        }
    }

    #[test]
    fn tyre_footprint_climbs_the_bevel_tracks_ribs_and_drops_back_to_asphalt() {
        let sim = Simulator::new(Track::Proving, Config::default());
        let sample = |s, x| {
            let p = geometry::vertex(Track::Proving, s, x, 1.);
            sim.footprint(Point3::from(p), -V::y(), V::z(), V::x(), 2.)
                .unwrap()
                .p
                .y
        };
        for side in [-1., 1.] {
            let asphalt = sample(260., side * 2.5);
            let edge = sample(260., side * 2.7);
            let trough = sample(260., side * 3.3);
            let crest = sample(260.375, side * 3.3);
            assert!(asphalt < edge && edge < trough && crest - trough > 0.005);
            assert!((sample(300.2, side * 3.3) - asphalt).abs() < 1e-8);
        }
    }

    #[test]
    fn finite_width_and_longitudinal_footprints_detect_partial_kerb_support() {
        let sim = Simulator::with_geometry(Track::Proving, Config::default(), 3);
        let cast = |station, x| {
            let origin = Point3::from(geometry::vertex(Track::Proving, station, x, 1.));
            let centre = sim.contact(origin, -V::y(), 2.).unwrap();
            let footprint = sim.footprint(origin, -V::y(), V::z(), V::x(), 2.).unwrap();
            (centre, footprint)
        };
        let (centre, footprint) = cast(260., 2.65);
        assert!((centre.p.y - 0.05).abs() < 1e-9);
        assert!(
            (footprint.p.y - 0.09).abs() < 1e-9,
            "the tread edge must detect the raised kerb"
        );
        let (_, outside) = cast(260., 2.58);
        assert!((outside.p.y - 0.05).abs() < 1e-9);
        let (centre, footprint) = cast(239.96, 3.);
        assert!((centre.p.y - 0.05).abs() < 1e-9);
        assert!((footprint.p.y - 0.09).abs() < 1e-9);
        for (station, expected) in [(239.9, 0.05), (240.1, 0.09), (299.9, 0.09), (300.1, 0.05)] {
            assert!((cast(station, 3.).0.p.y - expected).abs() < 1e-9);
        }
        // Both longitudinal faces close the 4 cm lip, rather than leaving a hole.
        for (station, dir, expected) in [(239.9, V::z(), 240.), (300.1, -V::z(), 300.)] {
            let origin = Point3::from(geometry::vertex(Track::Proving, station, 3., 0.07));
            let lip = sim.contact(origin, dir, 0.2).unwrap();
            assert!((lip.p.z - expected).abs() < 1e-9);
            assert!(lip.n.z.abs() > 0.999);
        }
    }

    #[test]
    fn tyres_transfer_load_to_a_dynamic_support() {
        let mut sim = Simulator::new(Track::Proving, Config::default());
        let platform = sim.bodies.insert(
            RigidBodyBuilder::dynamic()
                .translation(V::new(0., 0.3, 40.))
                .build(),
        );
        sim.colliders.insert_with_parent(
            ColliderBuilder::cuboid(4., 0.05, 4.).mass(1000.).build(),
            platform,
            &mut sim.bodies,
        );
        sim.queries.update(&sim.colliders);
        sim.bodies[sim.chassis].set_translation(V::new(0., 0.98, 40.), true);
        sim.substep(Input::default(), SUB_DT, 0);
        let load = sim
            .state
            .wheels
            .iter()
            .map(|w| {
                assert_eq!(w.material, Some(Surface::Object));
                w.load
            })
            .sum::<f64>();
        assert!(load > 0.);
        assert!((sim.bodies[platform].linvel().y + (G + load / 1000.) * SUB_DT).abs() < 1e-8);
    }

    #[test]
    fn ray_hit_records_moving_surface_velocity_without_penetration() {
        let mut sim = Simulator::new(Track::Proving, Config::default());
        let platform = sim.bodies.insert(
            RigidBodyBuilder::kinematic_velocity_based()
                .translation(V::new(0., 0.2, 40.))
                .linvel(V::new(0., 0., 2.))
                .build(),
        );
        sim.colliders.insert_with_parent(
            ColliderBuilder::cuboid(4., 0.05, 4.).build(),
            platform,
            &mut sim.bodies,
        );
        sim.queries.update(&sim.colliders);
        sim.bodies[sim.chassis].set_translation(V::new(0., 1.1, 40.), true);
        sim.bodies[sim.chassis].set_linvel(V::new(0., 0., 2.), true);
        sim.assemble(
            Input {
                clutch: 1.,
                ..Default::default()
            },
            SUB_DT,
        );
        for wheel in sim.state.wheels {
            assert_eq!(wheel.road_velocity, [0., 0., 2.]);
            assert!(!wheel.contact);
            assert_eq!(wheel.load, 0.);
            assert_eq!(wheel.force, [0.; 3]);
            assert_eq!(
                V::from(wheel.road_velocity) - sim.bodies[sim.chassis].linvel(),
                V::zeros()
            );
        }
        // A stationary centre can still give different patch velocities at each axle.
        sim.bodies[platform].set_linvel(V::zeros(), true);
        sim.bodies[platform].set_angvel(V::y(), true);
        sim.assemble(
            Input {
                clutch: 1.,
                ..Default::default()
            },
            SUB_DT,
        );
        assert!(sim.state.wheels[0].road_velocity[0] > 1.);
        assert!(sim.state.wheels[2].road_velocity[0] < -1.);
        assert!(sim.state.wheels.iter().all(|w| !w.contact && w.load == 0.));
    }
}
