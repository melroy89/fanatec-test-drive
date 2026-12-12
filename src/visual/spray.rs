//! Short-lived wheel spray, loose surface plumes and breakaway smoke.
//! Simulation ticks control emission, so a change in FPS does not change density.
use super::{Session, View, cameras, drive, skid_marks::slide_speed};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::NotShadowCaster,
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
    render::render_resource::PrimitiveTopology,
};
use drive_sim::{
    DT, Surface,
    physics::{RoadCondition, WheelState},
};

// Four wheels at 60 emissions/s with a maximum lifetime of 1.2 s.
const CAPACITY: usize = 300;

struct Puff {
    origin: Vec3,
    velocity: Vec3,
    tint: Vec4,
    age: f32,
    lifetime: f32,
    angle: f32,
}

fn emission(road: RoadCondition, w: &WheelState) -> Option<(Vec4, f32)> {
    if w.load < 700. || w.contact_patch.is_none() {
        return None;
    }
    let surface = w.material?;
    if matches!(surface, Surface::Air | Surface::Object | Surface::Ice) {
        return None;
    }
    let slip = slide_speed(w) as f32;
    let motion = ((w.contact_vx.abs() as f32 + 0.4 * slip - 2.) / 14.).clamp(0., 1.);
    let (rgb, density, life) = match road {
        RoadCondition::Snow => (vec3(0.65, 0.77, 0.89), motion * 0.25, 0.77),
        RoadCondition::Wet => (vec3(0.35, 0.43, 0.49), motion * 0.20, 0.56),
        RoadCondition::Ice => return None,
        _ if surface == Surface::Grass => (vec3(0.28, 0.21, 0.10), motion * 0.11, 0.81),
        RoadCondition::Gravel if surface == Surface::Asphalt => {
            (vec3(0.52, 0.34, 0.17), motion * 0.23, 1.2)
        }
        _ if w.grip_demand >= 1. && slip > 3. => (
            vec3(0.48, 0.51, 0.55),
            0.17 * ((slip - 3.) / 8.).min(1.),
            1.04,
        ),
        _ => return None,
    };
    (density > 0.005).then_some((rgb.extend(density * (w.load as f32 / 2200.).min(1.)), life))
}

#[derive(Component)]
struct Wake;

#[derive(Resource, Default)]
struct Spray {
    puffs: Vec<Puff>,
    tick: u64,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Spray>()
        .add_systems(Startup, setup)
        .add_systems(FixedUpdate, emit.after(drive))
        .add_systems(Update, draw.after(cameras::frame));
}

fn setup(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let indices = (0..CAPACITY as u16)
        .flat_map(|i| {
            let a = 4 * i;
            [a, a + 1, a + 2, a + 2, a + 1, a + 3]
        })
        .collect();
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; CAPACITY * 4])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0_f32; 4]; CAPACITY * 4])
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        [[0.0_f32, 0.], [1., 0.], [0., 1.], [1., 1.]].repeat(CAPACITY),
    )
    .with_inserted_indices(Indices::U16(indices));
    let mist = materials.add(StandardMaterial {
        base_color_texture: Some(assets.load("surfaces/mist.ktx2")),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Wake,
        Visibility::Hidden,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(mist),
        NoFrustumCulling,
        NotShadowCaster,
    ));
}

fn emit(s: NonSend<Session>, view: Res<View>, mut spray: ResMut<Spray>) {
    let tick = s.car.tick;
    if s.recovered || view.garage || s.done || tick < spray.tick {
        spray.puffs.clear();
        spray.tick = tick;
        return;
    }
    if tick == spray.tick || view.paused_for_focus {
        return;
    }
    let dt = (tick - spray.tick) as f32 * DT as f32;
    spray.tick = tick;
    spray.puffs.retain_mut(|p| {
        p.age += dt;
        p.age < p.lifetime
    });
    let Some(state) = &s.car.dynamics else { return };
    let vec = |a: [f64; 3]| Vec3::from_array(a.map(|n| n as f32));
    for (i, w) in state.wheels.iter().enumerate() {
        if (tick as usize + i) % 2 != 0 || spray.puffs.len() >= CAPACITY {
            continue;
        }
        let Some([at, n]) = w.contact_patch else {
            continue;
        };
        let Some((mut tint, lifetime)) = emission(s.road(), w) else {
            continue;
        };
        let outward = (vec(w.hub) - vec(state.wheels[i ^ 1].hub)).normalize_or_zero();
        let angle = ((tick as u32)
            .wrapping_mul(2654435761)
            .wrapping_add(i as u32 * 751361917)
            >> 8) as f32
            * (std::f32::consts::TAU / 16777216.);
        let (sin, cos) = angle.sin_cos();
        if i < 2 {
            tint.w *= 0.54;
        }
        spray.puffs.push(Puff {
            origin: vec(at) + vec(n) * 0.066 + outward * (0.059 * cos),
            velocity: vec(state.velocity) * 0.21
                + outward * (1.12 + sin * 1.39)
                + vec(n) * (1.33 + cos * 0.7),
            tint,
            lifetime,
            angle,
            age: 0.,
        });
    }
}

fn draw(
    spray: Res<Spray>,
    view: Res<View>,
    camera: Single<&Transform, With<Camera3d>>,
    wake: Single<(&Mesh3d, &mut Visibility), With<Wake>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (handle, mut visible) = wake.into_inner();
    if spray.puffs.is_empty() || view.garage {
        visible.set_if_neq(Visibility::Hidden);
        return;
    }
    visible.set_if_neq(Visibility::Inherited);
    let mut mesh = meshes.get_mut(&handle.0).expect("wheel spray mesh");
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        unreachable!()
    };
    for (verts, p) in positions.chunks_exact_mut(4).zip(&spray.puffs) {
        let t = p.age / p.lifetime;
        let centre = p.origin + p.velocity * p.age * (1. - t * 0.38);
        let (sin, cos) = (p.angle + t * 0.52).sin_cos();
        let x = camera.rotation * vec3(cos, sin, 0.) * (0.14 + t * 0.84);
        let y = camera.rotation * vec3(-sin, cos, 0.) * (0.12 + t * 0.93);
        verts.copy_from_slice(
            &[
                centre - x - y,
                centre + x - y,
                centre - x + y,
                centre + x + y,
            ]
            .map(|v| v.to_array()),
        );
    }
    positions[spray.puffs.len() * 4..].fill([0.; 3]);
    let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
    else {
        unreachable!()
    };
    for (verts, p) in colors.chunks_exact_mut(4).zip(&spray.puffs) {
        let mut color = p.tint;
        color.w *= (1. - p.age / p.lifetime).powi(2);
        verts.fill(color.to_array());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spray_needs_motion_and_a_supported_contact() {
        let mut wheel = WheelState {
            load: 3200.,
            material: Some(Surface::Asphalt),
            contact_patch: Some([[0.; 3], [0., 1., 0.]]),
            ..default()
        };
        assert!(emission(RoadCondition::Wet, &wheel).is_none());
        wheel.contact_vx = 16.;
        assert!(emission(RoadCondition::Wet, &wheel).is_some());
        assert!(emission(RoadCondition::Dry, &wheel).is_none());
        wheel.grip_demand = 1.2;
        wheel.longitudinal_slip = 0.6;
        assert!(emission(RoadCondition::Dry, &wheel).is_some());
        wheel.material = Some(Surface::Ice);
        assert!(emission(RoadCondition::Dry, &wheel).is_none());
        wheel.material = Some(Surface::Asphalt);
        wheel.load = 0.;
        assert!(emission(RoadCondition::Wet, &wheel).is_none());
        wheel.load = 3200.;
        wheel.contact_patch = None;
        assert!(emission(RoadCondition::Snow, &wheel).is_none());
    }
}
