//! Per-vehicle finishes. Both cars instance the same glTF materials, so replace
//! their primitive handles instead of editing the imported assets in place.
use super::{Session, Vehicle, View, WorldObject, preferences};
use bevy::{gltf::GltfMaterialName, prelude::*};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Paint {
    pub name: &'static str,
    pub rgb: [u8; 3],
}

pub(super) const PAINTS: [Paint; 7] = [
    Paint {
        name: "Racing red",
        rgb: [168, 9, 11],
    },
    Paint {
        name: "Midnight blue",
        rgb: [13, 57, 159],
    },
    Paint {
        name: "Glacier white",
        rgb: [204, 211, 216],
    },
    Paint {
        name: "Signal yellow",
        rgb: [251, 169, 5],
    },
    Paint {
        name: "Forest green",
        rgb: [7, 85, 67],
    },
    Paint {
        name: "Sunset orange",
        rgb: [232, 70, 5],
    },
    Paint {
        name: "Graphite",
        rgb: [60, 67, 78],
    },
];

impl Default for Paint {
    fn default() -> Self {
        PAINTS[0]
    }
}

impl Paint {
    pub fn load() -> Self {
        let saved = preferences::read("paint");
        PAINTS
            .into_iter()
            .find(|p| Some(p.name) == saved.as_deref())
            .unwrap_or_default()
    }

    pub fn choose(&mut self, paint: Paint) -> anyhow::Result<()> {
        *self = paint;
        preferences::write("paint", self.name)
    }

    pub fn next(self) -> Paint {
        PAINTS[(PAINTS.iter().position(|p| *p == self).unwrap_or_default() + 1) % PAINTS.len()]
    }

    pub fn color(self) -> Color {
        let [r, g, b] = self.rgb;
        Color::srgb_u8(r, g, b)
    }

    fn finish(self) -> StandardMaterial {
        StandardMaterial {
            base_color: self.color(),
            metallic: 0.62,
            perceptual_roughness: 0.208,
            clearcoat: 1.,
            clearcoat_perceptual_roughness: 0.091,
            ..default()
        }
    }
}

#[derive(Resource)]
struct Trim {
    paint: Handle<StandardMaterial>,
    lead: Handle<StandardMaterial>,
    brakes: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    plate: Handle<StandardMaterial>,
    wheels: Handle<StandardMaterial>,
    lcd: Handle<StandardMaterial>,
    paint_code: Paint,
    stopping: bool,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, (prepare, shadows.after(super::setup)))
        .add_systems(
            Update,
            (
                finish,
                signals.after(super::controls),
                ground.after(super::draw).after(super::draw_objects),
            ),
        );
}

fn brake_lens(stopping: bool) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(0.35, 0.003, 0.002),
        emissive: if stopping {
            LinearRgba::rgb(5.6, 0.021, 0.004)
        } else {
            LinearRgba::rgb(0.88, 0.002, 0.001)
        },
        perceptual_roughness: 0.18,
        metallic: 0.35,
        ..default()
    }
}

fn prepare(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    view: Res<View>,
) {
    let plate = assets.load("alpine/plate.ktx2");
    commands.insert_resource(Trim {
        paint: materials.add(view.paint.finish()),
        lead: materials.add(PAINTS[2].finish()),
        brakes: materials.add(brake_lens(false)),
        plate: materials.add(StandardMaterial {
            base_color_texture: Some(plate.clone()),
            // Map the original badge's inset UV rectangle to the whole enamel plate.
            uv_transform: bevy::math::Affine2::from_scale_angle_translation(
                Vec2::new(1. / 0.896, 1. / 1.087),
                0.,
                Vec2::new(-0.052 / 0.896, 0.0435 / 1.087),
            ),
            emissive_texture: Some(plate),
            emissive: LinearRgba::rgb(0.14, 0.14, 0.14),
            perceptual_roughness: 0.43,
            reflectance: 0.33,
            metallic: 0.16,
            ..default()
        }),
        glass: materials.add(StandardMaterial {
            base_color: Color::srgba(0.065, 0.113, 0.15, 0.75),
            alpha_mode: AlphaMode::Blend,
            metallic: 0.42,
            perceptual_roughness: 0.082,
            reflectance: 0.42,
            ..default()
        }),
        lcd: materials.add(StandardMaterial {
            base_color: Color::srgb(0.018, 0.03, 0.05),
            unlit: true,
            ..default()
        }),
        wheels: materials.add(StandardMaterial {
            base_color: Color::srgb(0.28, 0.30, 0.32),
            metallic: 0.92,
            perceptual_roughness: 0.23,
            ..default()
        }),
        paint_code: view.paint,
        stopping: false,
    });
}

fn finish(
    trim: Res<Trim>,
    mut meshes: Query<
        (
            Entity,
            &GltfMaterialName,
            &mut MeshMaterial3d<StandardMaterial>,
            &mut Transform,
        ),
        Added<GltfMaterialName>,
    >,
    parents: Query<&ChildOf>,
    player: Query<(), With<Vehicle>>,
    objects: Query<&WorldObject>,
) {
    for (entity, name, mut material, mut pose) in &mut meshes {
        let Some(driven) = parents.iter_ancestors(entity).find_map(|e| {
            if player.contains(e) {
                Some(true)
            } else {
                objects.get(e).ok().filter(|o| o.1).map(|_| false)
            }
        }) else {
            continue;
        };
        material.0 = match name.0.as_str() {
            "Paint 1 Carmine" if driven => trim.paint.clone(),
            "Paint 1 Carmine" => trim.lead.clone(),
            "Brakelight" if driven => trim.brakes.clone(),
            "Glass" => trim.glass.clone(),
            "License" => {
                // Fit the wider European plate to the sloping rear fascia.
                pose.scale = Vec3::new(1.74, 1., 1.21);
                pose.translation += Vec3::new(0., 0.043, -0.013);
                trim.plate.clone()
            }
            "Dashboard" if driven => trim.lcd.clone(),
            "Rim1" => trim.wheels.clone(),
            _ => continue,
        };
    }
}

fn signals(
    session: NonSend<Session>,
    view: Res<View>,
    mut trim: ResMut<Trim>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if trim.paint_code != view.paint {
        trim.paint_code = view.paint;
        if let Some(mut paint) = materials.get_mut(&trim.paint) {
            *paint = view.paint.finish();
        }
    }
    let stopping = session.input.brake > 0.015 || session.input.handbrake > 0.05;
    if trim.stopping != stopping {
        trim.stopping = stopping;
        if let Some(mut lenses) = materials.get_mut(&trim.brakes) {
            *lenses = brake_lens(stopping);
        }
    }
}

// Short-range contact darkening is independent of the sun and its cascade
// resolution. A feathered belly and four smaller, darker tyre patches form
// one reusable indexed surface, kept horizontal even as the sprung body rolls.
#[derive(Component)]
struct Contact(Entity);

fn shadows(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cars: Query<(Entity, Option<&WorldObject>), Or<(With<Vehicle>, With<WorldObject>)>>,
) {
    use bevy::{
        asset::RenderAssetUsages, light::NotShadowCaster, mesh::Indices,
        render::render_resource::PrimitiveTopology,
    };
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    const COLUMNS: u32 = 44;
    for j in 0..=72 {
        let z = (j as f32 - 36.) * 0.079 + 0.21;
        for i in 0..=COLUMNS {
            let x = (i as f32 - 22.) * 0.065;
            let smooth = |d: f32| {
                let t = (1. - d).clamp(0., 1.);
                t * t * (3. - 2. * t)
            };
            let edge = (vec2(x.abs(), (z - 0.21).abs()) - vec2(0.61, 1.66)).max(Vec2::ZERO);
            let body = smooth(edge.length() / 0.77) * 0.83;
            let hub = vec2(
                (x.abs() - 0.98) * 1.25,
                (z - 1.485).abs().min((z + 1.314).abs()),
            );
            let tyre = smooth((hub.length() - 0.08) / 0.42) * 0.95;
            let k = positions.len() as u32;
            positions.push([x, 0., z]);
            colors.push([0.001, 0.002, 0.005, body + (1. - body) * tyre]);
            if i < COLUMNS && j < 72 {
                let b = k + COLUMNS + 1;
                indices.extend([k, b, k + 1, k + 1, b, b + 1]);
            }
        }
    }
    let shadow = meshes.add(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices)),
    );
    let dark = materials.add(StandardMaterial {
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    for (entity, object) in &cars {
        if object.is_some_and(|o| !o.1) {
            continue;
        }
        commands.spawn((
            Contact(entity),
            NotShadowCaster,
            Mesh3d(shadow.clone()),
            MeshMaterial3d(dark.clone()),
        ));
    }
}

fn ground(cars: Query<&Transform, Without<Contact>>, mut shade: Query<(&Contact, &mut Transform)>) {
    for (parent, mut pose) in &mut shade {
        let Ok(chassis) = cars.get(parent.0) else {
            continue;
        };
        let direction = chassis.rotation * Vec3::Z;
        pose.translation = chassis.translation.with_y(0.054);
        pose.rotation = Quat::from_rotation_y(direction.x.atan2(direction.z));
        pose.scale =
            chassis.scale * (1. - (chassis.translation.y - 0.12).max(0.) * 1.6).clamp(0.01, 1.);
    }
}
