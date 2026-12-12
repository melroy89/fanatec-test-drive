//! Live instruments fitted to the sloping LCD in the concept car.
use super::{Session, Vehicle, View, cameras::Mode};
use bevy::{
    asset::RenderAssetUsages, light::NotShadowCaster, mesh::VertexAttributeValues, prelude::*,
    render::render_resource::PrimitiveTopology,
};

#[derive(Component)]
struct SteeringColumn(Quat);

#[derive(Component)]
struct Dash;

const REVS: usize = 20;
const LAMPS: usize = 4 * 7 + REVS;
const OFF: [f32; 4] = [0.012, 0.017, 0.024, 1.];
const WHITE: [f32; 4] = [2.4, 2.4, 2.4, 1.];
const YELLOW: [f32; 4] = [2.6, 1.38, 0.01, 1.];
const RED: [f32; 4] = [3., 0.06, 0.03, 1.];

pub(super) fn install(app: &mut App) {
    app.add_systems(Update, (bind, steer, display.after(super::controls)));
}

fn bind(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    players: Query<Entity, With<Vehicle>>,
    parts: Query<(Entity, &Name, &Transform), (Added<Name>, Without<Mesh3d>)>,
    parents: Query<&ChildOf>,
) {
    for (entity, name, transform) in &parts {
        if name.as_str() != "InteriorSteeringCylinder" {
            continue;
        }
        let Some(car) = parents
            .iter_ancestors(entity)
            .find(|e| players.contains(*e))
        else {
            continue;
        };
        // The exported steering column has 15 degrees of lock at rest.
        let centred = transform.rotation * Quat::from_rotation_y(15_f32.to_radians());
        commands.entity(entity).insert(SteeringColumn(centred));
        commands.entity(car).with_child((
            Dash,
            NotShadowCaster,
            Mesh3d(meshes.add(screen())),
            MeshMaterial3d(materials.add(StandardMaterial {
                unlit: true,
                cull_mode: None,
                ..default()
            })),
        ));
    }
}

fn steer(session: NonSend<Session>, mut columns: Query<(&SteeringColumn, &mut Transform)>) {
    let lock = if session.lock_degrees == 0 {
        session.physical_degrees
    } else {
        session.lock_degrees
    };
    let angle = -session.input.steer as f32 * (lock as f32 * 0.5).to_radians();
    for (rest, mut transform) in &mut columns {
        transform.rotation = rest.0 * Quat::from_rotation_y(angle);
    }
}

fn screen() -> Mesh {
    let mut positions = Vec::with_capacity(LAMPS * 6);
    // Millimetres in the dash plane. Local +X is driver-left, +Z is forward.
    let mut lamp = |x: f32, y: f32, w: f32, h: f32| {
        for (u, v) in [(0., 0.), (1., 0.), (0., 1.), (1., 0.), (1., 1.), (0., 1.)] {
            let b = y + v * h;
            positions.push([
                -(x + u * w) * 0.001 - 0.006,
                0.705 + b * 0.001,
                1.238 + b * 0.00036,
            ]);
        }
    };
    for x in [-94., -58., -22., 58.] {
        for (y, width) in [(42., 23.), (22., 23.), (2., 23.)] {
            lamp(x, y, width, 4.);
        }
        for y in [26., 6.] {
            lamp(x - 2., y, 4., 16.);
            lamp(x + 21., y, 4., 16.);
        }
    }
    for i in 0..REVS {
        lamp(i as f32 * 11.7 - 116., 54., 9., 8.);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![OFF; LAMPS * 6])
}

fn code(n: usize) -> u8 {
    // Top, centre, bottom, upper left/right, lower left/right.
    [
        0b1111101, 0b1010000, 0b0110111, 0b1010111, 0b1011010, 0b1001111, 0b1101111, 0b1010001,
        0b1111111, 0b1011111,
    ][n % 10]
}

fn display(
    session: NonSend<Session>,
    view: Res<View>,
    screens: Query<&Mesh3d, With<Dash>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut previous: Local<Option<(usize, usize, i8)>>,
) {
    if view.garage || view.camera_mode != Mode::Cockpit {
        return;
    }
    let Ok(handle) = screens.single() else { return };
    let speed = session.car.speed_kmh().round() as usize;
    let gear = super::displayed_gear(&session.car);
    let revs = session.car.dynamics.as_ref().map_or(0, |d| {
        (d.engine_omega * 60. / std::f64::consts::TAU / 400.).round() as usize
    });
    let next = Some((speed, revs, gear));
    if *previous == next {
        return;
    }
    let Some(mut mesh) = meshes.get_mut(&handle.0) else {
        return;
    };
    let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
    else {
        return;
    };
    *previous = next;
    let codes = [
        if speed >= 100 { code(speed / 100) } else { 0 },
        if speed >= 10 { code(speed / 10) } else { 0 },
        code(speed),
        match gear {
            -1 => 0b0100010, // r
            0 => 0b1100010,  // n
            _ => code(gear as usize),
        },
    ];
    for (i, chip) in colors.chunks_exact_mut(6).enumerate() {
        let color = if i < 28 {
            if codes[i / 7] & (1 << (i % 7)) == 0 {
                OFF
            } else if i >= 21 {
                YELLOW
            } else {
                WHITE
            }
        } else {
            match i - 28 {
                n if n >= revs => OFF,
                15.. => RED,
                12.. => YELLOW,
                _ => WHITE,
            }
        };
        chip.fill(color);
    }
}
