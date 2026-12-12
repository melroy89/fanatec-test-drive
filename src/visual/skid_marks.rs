//! Contact-aligned rubber trails for the driven car.
use super::{Session, View, drive};
use bevy::{
    asset::RenderAssetUsages, camera::visibility::NoFrustumCulling, light::NotShadowCaster,
    mesh::VertexAttributeValues, prelude::*, render::render_resource::PrimitiveTopology,
};
use drive_sim::{
    Car, Input, Surface,
    physics::{RoadCondition, WheelState},
};

const MAX_QUADS: usize = 2048;

#[derive(Clone, Copy)]
struct Patch {
    centre: Vec3,
    normal: Vec3,
    edge: Option<[Vec3; 2]>,
    tread: f32,
}

pub(super) fn slide_speed(w: &WheelState) -> f64 {
    let speed = w.contact_vx.abs();
    (w.longitudinal_slip * speed.max(2.)).hypot(w.slip_angle.tan() * speed.max(0.1))
}

impl Patch {
    fn from_wheel(w: &WheelState, continuing: bool, rolling: bool) -> Option<Self> {
        let [point, normal] = w.contact_patch?;
        // Hysteresis keeps a genuine breakaway visible as the tyre starts to hook up.
        let min_slide = if continuing { 0.8 } else { 1.8 };
        if !matches!(w.material, Some(Surface::Asphalt | Surface::Cobbles))
            || w.load < 700.
            || (!rolling && (w.grip_demand < 0.95 || slide_speed(w) < min_slide))
        {
            return None;
        }
        let normal = Vec3::from_array(normal.map(|x| x as f32));
        // The highest footprint sample can switch between opposite tread
        // edges over cobbles. Keep the trail centred below the wheel hub.
        let hit = Vec3::from_array(point.map(|x| x as f32));
        let hub = Vec3::from_array(w.hub.map(|x| x as f32));
        let centre = hub - normal * (hub - hit).dot(normal);
        Some(Self {
            centre: centre + normal * 0.006,
            normal,
            edge: None,
            tread: 0.,
        })
    }

    fn edges(self, delta: Vec3) -> [Vec3; 2] {
        let half_width = self.normal.cross(delta).normalize_or_zero() * 0.095;
        [self.centre - half_width, self.centre + half_width]
    }
}

/// Distance travelled since pulling away. Both driven tyres share this interval.
#[derive(Default)]
struct Launch {
    stopped_at: Option<f64>,
}

impl Launch {
    fn active(&mut self, car: &Car, input: Input) -> bool {
        if car.speed.abs() < 0.25 {
            self.stopped_at = Some(car.metres);
        }
        let Some(start) = self.stopped_at else {
            return false;
        };
        if car.metres - start > 10. || car.speed < -0.25 {
            self.stopped_at = None;
            return false;
        }
        input.gas > 0.05 && input.brake < 0.1 && input.handbrake < 0.1
    }
}

#[derive(Resource)]
struct Marks {
    launch: Launch,
    road: RoadCondition,
    mesh: Handle<Mesh>,
    next: usize,
    last: [Option<Patch>; 4],
    tick: Option<u64>,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, setup)
        .add_systems(FixedUpdate, lay.after(drive));
}

fn setup(
    mut commands: Commands,
    s: NonSend<Session>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Bevy uploads the asset at startup. The first segment replaces this invisible quad.
    let mut positions = Vec::with_capacity(MAX_QUADS * 6);
    positions.resize(6, [0.0_f32; 3]);
    let mut uv = Vec::with_capacity(MAX_QUADS * 6);
    uv.resize(6, [0.0_f32; 2]);
    let mesh = meshes.add(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv),
    );
    let road = s.road();
    let material = materials.add(StandardMaterial {
        base_color_texture: Some(crate::circuit_art::repeat(
            &assets,
            "surfaces/tread.ktx2",
            false,
        )),
        base_color: match road {
            RoadCondition::Dry => Color::srgba(0.035, 0.03, 0.028, 0.61),
            RoadCondition::Wet => Color::srgba(0.063, 0.087, 0.11, 0.23),
            RoadCondition::Snow => Color::srgba(0.22, 0.27, 0.31, 0.19),
            RoadCondition::Gravel => Color::srgba(0.12, 0.084, 0.051, 0.15),
            RoadCondition::Ice => Color::srgba(0.74, 0.88, 0.96, 0.09),
        },
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material),
        NoFrustumCulling,
        NotShadowCaster,
    ));
    commands.insert_resource(Marks {
        launch: Launch::default(),
        road,
        mesh,
        next: 0,
        last: [None; 4],
        tick: None,
    });
}

fn lay(
    s: NonSend<Session>,
    view: Res<View>,
    mut marks: ResMut<Marks>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if s.recovered
        || s.done
        || view.garage
        || view.paused_for_focus
        || marks.tick.is_some_and(|t| t > s.car.tick)
    {
        marks.launch = Launch::default();
        marks.last = [None; 4];
        marks.tick = Some(s.car.tick);
        return;
    }
    if marks.tick == Some(s.car.tick) {
        return;
    }
    marks.tick = Some(s.car.tick);
    let Some(state) = &s.car.dynamics else { return };
    let launch = marks.launch.active(&s.car, s.input);
    let loose = matches!(marks.road, RoadCondition::Gravel | RoadCondition::Snow);
    for (i, w) in state.wheels.iter().enumerate() {
        let previous = marks.last[i];
        let current = Patch::from_wheel(w, previous.is_some(), loose || (launch && i >= 2));
        marks.last[i] = current;
        let (Some(a), Some(mut b)) = (previous, current) else {
            continue;
        };
        let delta = b.centre - a.centre;
        let distance = delta.length_squared();
        if distance < 0.32_f32.powi(2) {
            marks.last[i] = Some(a);
            continue;
        }
        if distance > 1.8_f32.powi(2) || a.normal.dot(b.normal) < 0.9 {
            continue;
        }
        let [al, ar] = a.edge.unwrap_or_else(|| a.edges(delta));
        let [bl, br] = b.edges(delta);
        b.edge = Some([bl, br]);
        let start_v = a.tread;
        let end_v = start_v + distance.sqrt() / 0.80;
        b.tread = end_v.fract();
        marks.last[i] = Some(b);
        let mut mesh = meshes.get_mut(&marks.mesh).expect("skid mark mesh");
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
        else {
            unreachable!()
        };
        let quad = [al, ar, bl, ar, br, bl].map(|v| v.to_array());
        let start = marks.next * 6;
        if start == positions.len() {
            positions.extend(quad);
        } else {
            positions[start..start + 6].copy_from_slice(&quad);
        }
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
        else {
            unreachable!()
        };
        let tex = [
            [0., start_v],
            [1., start_v],
            [0., end_v],
            [1., start_v],
            [1., end_v],
            [0., end_v],
        ];
        if start == uv.len() {
            uv.extend(tex);
        } else {
            uv[start..start + 6].copy_from_slice(&tex);
        }
        marks.next = (marks.next + 1) % MAX_QUADS;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drive_sim::{
        Track,
        physics::{Config, Simulator},
    };

    #[test]
    fn both_rear_tyres_leave_distance_spaced_marks_on_a_straight_launch() {
        for gas in [0.35, 1.] {
            check_launch(gas, 0., Surface::Asphalt);
            check_launch(gas, 135., Surface::Cobbles);
        }
    }

    fn check_launch(gas: f64, station: f64, surface: Surface) {
        let mut launch = Launch::default();
        let mut sim = Simulator::new(Track::Circuit, Config::default());
        let mut car = Car::new(Track::Circuit);
        sim.recover(station);
        let mut previous = [None::<Patch>; 4];
        let mut segments = [0; 4];
        let mut length = [0.; 4];
        let input = Input {
            gas,
            ..Default::default()
        };
        for _ in 0..1200 {
            sim.tick(&mut car, input);
            let paired = launch.active(&car, input);
            if car.metres > 9.5 {
                break;
            }
            for (i, wheel) in sim.state.wheels.iter().enumerate() {
                let current = Patch::from_wheel(wheel, previous[i].is_some(), paired && i >= 2);
                if let (Some(a), Some(b)) = (previous[i], current) {
                    if a.centre.distance(b.centre) < 0.32 {
                        continue;
                    }
                    assert_eq!(wheel.material, Some(surface));
                    length[i] += a.centre.distance(b.centre);
                    segments[i] += 1;
                }
                previous[i] = current;
            }
        }
        assert_eq!(&segments[..2], &[0, 0]);
        assert!(
            length[2] > 8.5 && length[3] > 8.5,
            "gas={gas} lengths={length:?}"
        );
        assert!((length[2] - length[3]).abs() < 0.5, "{length:?}");
    }
}
