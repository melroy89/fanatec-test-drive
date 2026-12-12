//! Foliage shares its placement and trunk radii with the collision world.
use super::*;
use bevy::{
    camera::visibility::VisibilityRange,
    light::{NotShadowCaster, NotShadowReceiver},
    pbr::{ExtendedMaterial, MaterialExtension},
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use std::f32::consts::TAU;

pub(crate) type Foliage = ExtendedMaterial<StandardMaterial, Detail>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub(crate) struct Detail {
    // Near and far limits of the coverage fade, snow accumulation and diffuse needle transmission.
    #[uniform(100)]
    layer: Vec4,
}

impl MaterialExtension for Detail {
    fn fragment_shader() -> ShaderRef {
        "shaders/foliage.wesl".into()
    }
}

struct Seed(u32);
impl Seed {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
}

fn radial(yaw: f32) -> Vec3 {
    Vec3::new(yaw.cos(), 0., yaw.sin())
}

// Bend each crown around the trunk. Normals point outwards from the canopy
// so the lighting follows its volume instead of flipping between flat cards.
fn crown(variant: usize) -> Mesh {
    let mut tree = Batch::default();
    let mut rng = Seed(347 + variant as u32);
    for plane in 0..3 {
        let angle = plane as f32 * TAU / 6.;
        let image = (variant + plane % 2) % 3;
        let width = 0.25 + 0.085 * rng.next();
        let base = -0.14 + 0.15 * rng.next();
        for row in 0..=6 {
            let v = row as f32 / 6.;
            let dir = radial(angle + (rng.next() - 0.5) * 0.38);
            for col in 0..=4 {
                if row < 6 && col < 4 {
                    tree.quad(5);
                }
                let u = col as f32 / 4.;
                let x = u * 2. - 1.;
                let y = base + v * (1. - base);
                let p = dir * (x * width) + Vec3::Y * y;
                let norm = dir * x + Vec3::Y * (0.32 + v * 0.48);
                let light = 0.36 + 0.42 * x.abs() + 0.37 * v;
                tree.vertex(
                    p,
                    norm,
                    [(image as f32 + u) / 3., 1. - v],
                    Vec3::splat(light),
                );
            }
        }
    }
    tree.mesh()
}

// Each tree has permanent individual boughs, graded from shaded stem to sunlit tip.
fn boughs(variant: usize) -> Mesh {
    let mut tree = Batch::default();
    let mut rng = Seed(1035 * variant as u32 + 11);
    for i in 0..115 {
        let h = i as f32 / 115.;
        let dir = radial(i as f32 * 2.4 + rng.next());
        let across = dir.cross(Vec3::Y);
        let y = 0.23 + 0.76 * h + rng.next() * 0.024;
        let len = (0.035 + 0.175 * (1. - h)) * (0.57 + 0.50 * rng.next());
        let sag = rng.next() * 0.55 + 0.12 - 0.55 * h;
        let hue = Vec3::new(0.73, 0.92, 0.85) * (0.68 + rng.next() * 0.48);
        let roll = (rng.next() - 0.5) * 1.8;
        for row in 0..=2 {
            let v = row as f32 / 2.;
            for col in 0..=2 {
                if row < 2 && col < 2 {
                    tree.quad(3);
                }
                let x = col as f32 - 1.;
                let offset = across * (0.36 * x) + Vec3::Y * (0.24 * x * roll - 0.19 * x.abs());
                let p = Vec3::Y * y + (dir * v - Vec3::Y * (v * (sag - 0.34 * v)) + offset) * len;
                let n = dir + across * x + Vec3::Y * 0.62;
                tree.vertex(p, n, [x * 0.5 + 0.5, 1. - v], hue * (0.40 + 0.82 * v));
            }
        }
    }
    tree.mesh()
}

pub(super) fn trees(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    layers: &mut Assets<Foliage>,
    assets: &AssetServer,
    t: Track,
    condition: RoadCondition,
) {
    let crowns = [0, 1, 2].map(|i| meshes.add(crown(i)));
    let branches = [0, 1, 2].map(|i| meshes.add(boughs(i)));
    let trunk = meshes.add(Cone::new(1., 1.).mesh().resolution(10));
    let bark = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "alpine/bark.ktx2", false)),
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(1., 7.)),
        perceptual_roughness: 0.94,
        ..default()
    });
    let snow = if condition == RoadCondition::Snow {
        1.
    } else {
        0.
    };
    let mut foliage = |path, layer, cutoff| {
        layers.add(ExtendedMaterial {
            base: StandardMaterial {
                base_color_texture: Some(assets.load(path)),
                base_color: Color::srgb(0.71, 0.68, 0.63),
                alpha_mode: AlphaMode::Mask(cutoff),
                perceptual_roughness: 0.95,
                reflectance: 0.12,
                cull_mode: None,
                ..default()
            },
            extension: Detail { layer },
        })
    };
    // Intersecting needle cards shadow each other differently as the camera moves
    // between cascades. Keep directional lighting and cast crown shadows onto the track.
    let needles = foliage("alpine/firs.ktx2", vec4(0., 0., snow, 0.48), 0.39);
    // Keep the same silhouette from the grid through the first bend. A distance
    // ramp on the twig alpha made branches grow out of the trunks on approach.
    let leaves = foliage("alpine/bough.ktx2", vec4(0., 0., snow, 0.58), 0.42);
    treeline(c, meshes, &needles, t);
    let mut rng = Seed(4922);
    for tree in drive_sim::scenery::forest(t) {
        let base = Vec3::from_array(tree.base.map(|v| v as f32));
        let height = tree.height as f32;
        let radius = tree.radius() as f32;
        // Low growth breaks up the line of exposed trunks. Keep it close
        // to the existing tree bases and out of the gravel and pit lane.
        for _ in 0..3 {
            let at = base + radial(rng.next() * TAU) * (0.4 + rng.next() * 3.2);
            let size = 1.7 + rng.next().powi(2) * 5.5;
            c.spawn((
                Mesh3d(crowns[tree.variant].clone()),
                MeshMaterial3d(needles.clone()),
                NotShadowReceiver,
                Transform::from_translation(at - Vec3::Y * (0.35 * size))
                    .with_rotation(Quat::from_rotation_y(rng.next() * TAU))
                    .with_scale(Vec3::new(size, size * 0.8, size)),
                NotShadowCaster,
            ));
        }
        let tr = Transform::from_translation(base)
            .with_scale(Vec3::splat(height))
            .with_rotation(Quat::from_rotation_y(tree.yaw as f32));
        c.spawn((
            Mesh3d(trunk.clone()),
            MeshMaterial3d(bark.clone()),
            Transform::from_translation(base + Vec3::Y * height * 0.5)
                .with_scale(Vec3::new(radius, height, radius)),
        ));
        c.spawn((
            Mesh3d(crowns[tree.variant].clone()),
            MeshMaterial3d(needles.clone()),
            NotShadowReceiver,
            tr,
        ));
        c.spawn((
            Mesh3d(branches[tree.variant].clone()),
            MeshMaterial3d(leaves.clone()),
            NotShadowReceiver,
            tr,
            NotShadowCaster,
        ));
    }
}

// Low wooded ridges break up the transition from the drivable valley to the
// mountain panorama. The three layers are outside the course on every route.
fn treeline(c: &mut Commands, meshes: &mut Assets<Mesh>, needles: &Handle<Foliage>, t: Track) {
    let (lo, hi) = bounds(t);
    let centre = (lo + hi) * 0.5;
    let extent = (hi - lo) * 0.5;
    let mut rng = Seed(9485);
    for outside in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        let along = outside.cross(Vec3::Y);
        let mut belt = Batch::default();
        for layer in 0..3 {
            let distance = [124., 160., 219.][layer];
            let span = extent.dot(along.abs()) + distance + 8.;
            let start = centre + outside * (extent.dot(outside.abs()) + distance);
            let phase = rng.next() * TAU;
            let mut s = -span;
            while s <= span {
                let ridge = 0.55 + 0.33 * (s * 0.039 + phase).sin() + 0.12 * (s * 0.12).cos();
                let height = 11. + 10. * rng.next() + (6. + layer as f32 * 13.) * ridge;
                let width = height * (0.25 + 0.13 * rng.next());
                let at = start + along * s + outside * (22. * rng.next());
                let kind = if rng.next() < 0.17 {
                    2.
                } else {
                    (rng.next() * 2.).floor()
                };
                let tint = vec3(0.70, 0.85, 0.95) * (0.5 + rng.next() * 0.65);
                belt.quad(2);
                for v in [0., 1.] {
                    for u in [0., 1.] {
                        let x = u * 2. - 1.;
                        let p = at + along * (width * x) + Vec3::Y * (v * height - 0.4);
                        let normal = Vec3::Y * 0.6 - outside + along * (0.6 * x);
                        belt.vertex(
                            p,
                            normal,
                            [(kind + u) / 3., 0.61 * (1. - v)],
                            tint * (0.31 + v * 0.64),
                        );
                    }
                }
                s += 2.2 + rng.next() * (3.3 + layer as f32 * 1.4);
            }
        }
        c.spawn((
            Mesh3d(meshes.add(belt.mesh())),
            MeshMaterial3d(needles.clone()),
            NotShadowReceiver,
            NotShadowCaster,
        ));
    }
}

// Lay out the grass from the actual route bounds. In particular Classic extends
// past X = -500, well outside the old fixed-size field.
fn bounds(t: Track) -> (Vec3, Vec3) {
    (0..=geometry::STATIONS)
        .map(|i| pos(t, i as f64 * LENGTH / geometry::STATIONS as f64, 0., 0.))
        .fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(p), hi.max(p)),
        )
}

pub(super) fn meadow(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    t: Track,
    condition: RoadCondition,
    mut verge: Ribbon,
) {
    let wintry = condition == RoadCondition::Snow;
    let (texture, tint) = if wintry {
        ("surfaces/snow.ktx2", Color::srgb(0.92, 0.96, 1.))
    } else {
        ("alpine/meadow.ktx2", Color::srgb(0.55, 0.74, 0.52))
    };
    let grass = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, texture, false)),
        base_color: tint,
        reflectance: 0.11,
        perceptual_roughness: 1.,
        ..default()
    });
    let ground_uv = |p: Vec3| [p.x / 5.5, p.z / 5.5];
    for (pt, uv) in verge.vertices.iter().zip(&mut verge.uv) {
        *uv = ground_uv(Vec3::from_array(*pt));
    }
    verge.spawn(c, meshes, grass.clone());
    let (min, max) = bounds(t);
    let grid = |low: f32, high: f32| {
        let start = (low / 5.).floor() as i32 - 40;
        let end = (high / 5.).ceil() as i32 + 40;
        std::iter::once(-2000.)
            .chain((start..=end).map(|i| 5. * i as f32))
            .chain(std::iter::once(2000.))
            .collect::<Vec<_>>()
    };
    let xs = grid(min.x, max.x);
    let zs = grid(min.z, max.z);
    let mut meadow = Batch::default();
    for (i, &z) in zs.iter().enumerate() {
        for (j, &x) in xs.iter().enumerate() {
            if i + 1 < zs.len() && j + 1 < xs.len() {
                let a = meadow.positions.len() as u32;
                let b = a + xs.len() as u32;
                meadow.triangles.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
            let p = Vec3::new(x, 0., z);
            let tone =
                (x * 0.23 + z * 0.16).sin() * (z * 0.31).cos() + (x * 0.066 - z * 0.08).sin();
            let shade = if wintry {
                Vec3::splat(0.93 + 0.04 * tone)
            } else {
                Vec3::new(0.77 + 0.21 * tone, 0.85 + 0.15 * tone, 0.78 + 0.08 * tone)
            };
            meadow.vertex(p, Vec3::Y, ground_uv(p), shade);
        }
    }
    c.spawn((
        Mesh3d(meshes.add(meadow.mesh())),
        MeshMaterial3d(grass),
        NotShadowCaster,
    ));
}

// Split the verge into batches so neither a long straight nor the full 1.73 km
// circuit is submitted to the GPU when only the next bend can be seen.
pub(super) fn verge(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    layers: &mut Assets<Foliage>,
    t: Track,
    condition: RoadCondition,
) {
    if condition == RoadCondition::Snow {
        return;
    }
    let blades = layers.add(ExtendedMaterial {
        base: StandardMaterial {
            reflectance: 0.07,
            perceptual_roughness: 1.,
            cull_mode: None,
            alpha_mode: AlphaMode::Mask(0.5),
            ..default()
        },
        extension: Detail {
            layer: vec4(32., 52., 0., 0.),
        },
    });
    let mut rng = Seed(2873);
    let mut rand = || rng.next();
    let pit = pos(t, 20., -13., 0.);
    for s in (0..LENGTH as usize).step_by(12) {
        let origin = pos(t, s as f64 + 6., 0., 0.);
        let length = pos(t, s as f64, 0., 0.).distance(pos(t, s as f64 + 12., 0., 0.));
        let mut batch = Batch::default();
        for _ in 0..(length * 67.) as usize {
            let station = s as f64 + f64::from(rand()) * 12.;
            let side = if rand() < 0.5 { -1. } else { 1. };
            let off = 6.43 + rand().powi(2) * 6.5;
            let at = pos(t, station, side * f64::from(off), 0.032);
            if at.distance_squared(pit) < 17. * 17. {
                continue;
            }
            let patch = ((at.x * 0.67).sin() * (at.z * 0.37).cos() + 1.) * 0.5;
            let h = (0.06 + rand() * 0.18) * (0.48 + patch) * (off - 6.05).min(1.);
            let tone = rand() * 0.8 + patch * 0.2;
            let color = Vec3::new(0.042, 0.09, 0.023).lerp(Vec3::new(0.24, 0.24, 0.063), tone);
            for _ in 0..7 {
                let dir = radial(rand() * TAU);
                let root = at - origin + dir * (rand() * 0.16);
                let width = dir.cross(Vec3::Y) * (0.009 + rand() * 0.011);
                let tip = root + dir * (0.08 * rand()) + Vec3::Y * (h * (0.48 + rand()));
                let i = batch.positions.len() as u32;
                batch.triangles.extend([i, i + 1, i + 2]);
                let n = Vec3::Y + dir * 0.65;
                batch.vertex(root - width, n, [0., 0.], color * 0.32);
                batch.vertex(root + width, n, [0., 0.], color * 0.32);
                batch.vertex_rgba(tip, n, [0., 0.], (color * 1.25).extend(0.51));
            }
        }
        if !batch.triangles.is_empty() {
            c.spawn((
                Mesh3d(meshes.add(batch.mesh())),
                MeshMaterial3d(blades.clone()),
                Transform::from_translation(origin),
                NotShadowCaster,
                VisibilityRange {
                    use_aabb: true,
                    ..VisibilityRange::abrupt(0., 84.)
                },
            ));
        }
    }
}
