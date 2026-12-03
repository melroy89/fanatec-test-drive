//! Render-only circuit geometry. Road stations and lateral boundaries are shared with the tyre model.
use super::visual::pos;
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::Indices,
    prelude::*,
    render::render_resource::PrimitiveTopology,
};
use drive_sim::{Surface, Track, surface};

#[derive(Default)]
struct Ribbon {
    vertices: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}
impl Ribbon {
    fn span(&mut self, t: Track, station: [f64; 2], edges: [(f64, f32); 2], uv: [[f32; 2]; 2]) {
        let start = self.vertices.len() as u32;
        for (end, at) in station.into_iter().enumerate() {
            for (side, (x, y)) in edges.into_iter().enumerate() {
                self.vertices.push(pos(t, at, x, y).to_array());
                self.uv.push([uv[0][side], uv[1][end]]);
            }
        }
        self.indices
            .extend([start, start + 1, start + 2, start + 1, start + 3, start + 2]);
    }
    fn spawn(
        self,
        c: &mut Commands,
        meshes: &mut Assets<Mesh>,
        material: Handle<StandardMaterial>,
    ) {
        if self.indices.is_empty() {
            return;
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.vertices)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_indices(Indices::U32(self.indices));
        mesh.compute_normals();
        mesh.generate_tangents()
            .expect("ribbon has non-degenerate UVs");
        c.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material)));
    }
}

fn repeat(assets: &AssetServer, name: &'static str, linear: bool) -> Handle<Image> {
    assets
        .load_builder()
        .with_settings(move |s: &mut ImageLoaderSettings| {
            s.is_srgb = !linear;
            s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..default()
            });
        })
        .load(name)
}

pub fn course(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    t: Track,
) {
    let road = |diffuse, normal, arm, tint| StandardMaterial {
        base_color_texture: Some(repeat(assets, diffuse, false)),
        normal_map_texture: Some(repeat(assets, normal, true)),
        metallic_roughness_texture: Some(repeat(assets, arm, true)),
        perceptual_roughness: 1.,
        reflectance: 0.26,
        base_color: tint,
        ..default()
    };
    let asphalt = mats.add(road(
        "asphalt_04.png",
        "asphalt_04_nor_gl.png",
        "asphalt_04_arm.png",
        Color::srgb(0.36, 0.39, 0.42),
    ));
    let stone = mats.add(road(
        "cobblestone_01.png",
        "cobblestone_01_nor_gl.png",
        "cobblestone_01_arm.png",
        Color::srgb(0.78, 0.77, 0.74),
    ));
    let ice = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "asphalt_04.png", false)),
        base_color: Color::srgb(0.49, 0.58, 0.63),
        perceptual_roughness: 0.14,
        metallic: 0.12,
        ..default()
    });
    let white = mats.add(Color::srgb(0.85, 0.84, 0.79));
    let red = mats.add(Color::srgb(0.65, 0.10, 0.06));
    let gravel = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "asphalt_04.png", false)),
        base_color: Color::srgb(0.63, 0.57, 0.47),
        reflectance: 0.14,
        perceptual_roughness: 1.,
        ..default()
    });
    let mut ribbons: [Ribbon; 6] = Default::default();
    let mut rail = Ribbon::default();
    let mut travelled = 0.;
    let rail_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.50, 0.54, 0.56),
        metallic: 0.68,
        perceptual_roughness: 0.41,
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    let post = meshes.add(Cuboid::new(0.13, 0.70, 0.13));
    for n in 0..960 {
        let a = n as f64 / 2.;
        let b = a + 0.5;
        let mid = (a + b) * 0.5;
        let next = travelled + pos(t, a, 0., 0.).distance(pos(t, b, 0., 0.));
        let uv = |left: f64, right: f64| {
            [
                [left as f32 / 3., right as f32 / 3.],
                [travelled / 3., next / 3.],
            ]
        };
        for (left, right) in [(-5.5, -2.7), (-2.7, 0.), (0., 2.7), (2.7, 5.5)] {
            let slot = match surface(t, mid, (left + right) * 0.5) {
                Surface::Cobbles => 1,
                Surface::Ice => 2,
                Surface::Kerb => {
                    if (travelled / 1.3) as u32 % 2 == 0 {
                        3
                    } else {
                        4
                    }
                }
                _ => 0,
            };
            ribbons[slot].span(t, [a, b], [(left, 0.05), (right, 0.05)], uv(left, right));
        }
        for side in [-1., 1.] {
            let x = side * 5.36;
            ribbons[3].span(
                t,
                [a, b],
                [(x - 0.055, 0.063), (x + 0.055, 0.063)],
                uv(x - 0.055, x + 0.055),
            );
            let (left, right) = if side < 0. { (-6.3, -5.5) } else { (5.5, 6.3) };
            ribbons[5].span(t, [a, b], [(left, 0.035), (right, 0.035)], uv(left, right));
        }
        // Outside barriers leave the start and the slalom approaches open.
        let side = if (38.0..137.).contains(&mid) || (300.0..372.).contains(&mid) {
            -1.
        } else if (175.0..275.).contains(&mid) {
            1.
        } else {
            0.
        };
        if side != 0. {
            let x = 7.6 * side;
            let ribs = [
                (0.0, 0.47),
                (-0.09, 0.54),
                (0.0, 0.64),
                (-0.09, 0.74),
                (0.0, 0.82),
            ];
            for pair in ribs.windows(2) {
                rail.span(
                    t,
                    [a, b],
                    [
                        (x + side * pair[0].0, pair[0].1),
                        (x + side * pair[1].0, pair[1].1),
                    ],
                    [[0., 1.], [travelled, next]],
                );
            }
            if n % 6 == 0 {
                c.spawn((
                    Mesh3d(post.clone()),
                    MeshMaterial3d(rail_mat.clone()),
                    Transform::from_translation(pos(t, mid, x + side * 0.08, 0.35)),
                ));
            }
        }
        travelled = next;
    }
    for (r, m) in ribbons
        .into_iter()
        .zip([asphalt, stone, ice, white, red, gravel])
    {
        r.spawn(c, meshes, m)
    }
    rail.spawn(c, meshes, rail_mat);
    let grass = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "alpine/meadow.png", false)),
        base_color: Color::srgb(0.70, 0.92, 0.57),
        reflectance: 0.11,
        perceptual_roughness: 1.,
        ..default()
    });
    let centres = centreline(t);
    let mut positions = Vec::new();
    let mut uv = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    // A flat safety margin around the course blends into rolling pasture.
    let rows = if t.open_lane() { 141 } else { 99 };
    const COLS: usize = 97;
    for row in 0..rows {
        for col in 0..COLS {
            let x = (col as f32 - 48.) * 8.;
            let z = (row as f32 - 44.) * 8.;
            let y = ground(&centres, x, z);
            positions.push([x, y, z]);
            uv.push([x / 5.5, z / 5.5]);
            let shade = 0.82 + 0.12 * (x * 0.055 + z * 0.019).sin() * (z * 0.031).cos();
            colors.push([shade, shade, shade, 1.]);
            if col + 1 < COLS && row + 1 < rows {
                let i = (row * COLS + col) as u32;
                let j = i + COLS as u32;
                indices.extend([i, j, i + 1, i + 1, j, j + 1]);
            }
        }
    }
    let mut meadow = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(indices));
    meadow.compute_normals();
    c.spawn((Mesh3d(meshes.add(meadow)), MeshMaterial3d(grass)));
}
fn centreline(t: Track) -> Vec<Vec3> {
    (0..=480)
        .step_by(2)
        .map(|s| pos(t, s as f64, 0., 0.))
        .collect()
}
fn ground(centres: &[Vec3], x: f32, z: f32) -> f32 {
    let p = Vec3::new(x, 0., z);
    let distance = centres
        .iter()
        .map(|c| p.distance_squared(*c))
        .fold(f32::INFINITY, f32::min)
        .sqrt();
    let mix = ((distance - 24.) / 60.).clamp(0., 1.);
    -0.13
        + mix
            * mix
            * (3. - 2. * mix)
            * (7. + 3.8 * (x * 0.038 + z * 0.019).sin() + 3. * (z * 0.052).cos())
}
#[derive(Component)]
pub struct Fir;
pub fn landscape(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    t: Track,
) {
    let quad = meshes.add(Rectangle::default());
    let firs = ["alpine/fir-0.png", "alpine/fir-1.png", "alpine/fir-2.png"].map(|file| {
        mats.add(StandardMaterial {
            base_color_texture: Some(assets.load(file)),
            unlit: true,
            alpha_mode: AlphaMode::Mask(0.40),
            cull_mode: None,
            ..default()
        })
    });
    let centre = centreline(t);
    let mut rng = 2873_u32;
    let mut rand = || {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (rng >> 8) as f32 / 16777216.
    };
    for n in 0..550 {
        let station = f64::from(rand()) * 480.;
        let side = if n % 2 == 0 { 1. } else { -1. };
        let base = pos(t, station, side * f64::from(13. + rand() * 105.), 0.);
        if centre.iter().any(|p| base.distance_squared(*p) < 12. * 12.)
            || base.distance_squared(pos(t, 20., -13., 0.)) < 20. * 20.
        {
            continue;
        }
        let mut base = base;
        base.y = ground(&centre, base.x, base.z);
        let h = 8. + rand() * 14.;
        let width = [0.347, 0.401, 0.436][n % 3];
        c.spawn((
            Fir,
            Mesh3d(quad.clone()),
            MeshMaterial3d(firs[n % 3].clone()),
            Transform::from_translation(base + Vec3::Y * (h * 0.49 - 0.15)).with_scale(Vec3::new(
                h * width,
                h,
                1.,
            )),
        ));
    }
    // Batch the verge into one mesh. Keep blades beyond the gravel runoff and pit apron.
    let mut blades = Vec::new();
    let mut colors = Vec::new();
    for _ in 0..16500 {
        let station = f64::from(rand()) * 480.;
        let side = if rand() < 0.5 { -1. } else { 1. };
        let off = 6.48 + rand().powi(2) * 13.;
        let origin = pos(t, station, side * f64::from(off), -0.12);
        if origin.distance_squared(pos(t, 20., -13., 0.)) < 15. * 15. {
            continue;
        }
        let height = 0.07 + rand() * 0.23;
        let tint = rand();
        for _ in 0..4 {
            let angle = rand() * std::f32::consts::TAU;
            let dir = Vec3::new(angle.sin(), 0., angle.cos());
            let root = origin + dir * rand() * 0.17;
            let width = Vec3::new(-dir.z, 0., dir.x) * (0.009 + rand() * 0.009);
            blades.extend([
                (root - width).to_array(),
                (root + width).to_array(),
                (root + dir * 0.10 + Vec3::Y * height).to_array(),
            ]);
            colors.extend([
                [0.12 + tint * 0.09, 0.17 + tint * 0.06, 0.07, 1.],
                [0.12 + tint * 0.09, 0.17 + tint * 0.06, 0.07, 1.],
                [
                    0.22 + tint * 0.17,
                    0.25 + tint * 0.11,
                    0.10 + tint * 0.04,
                    1.,
                ],
            ]);
        }
    }
    let verge = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, blades)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    c.spawn((
        Mesh3d(meshes.add(verge)),
        MeshMaterial3d(mats.add(StandardMaterial {
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        bevy::light::NotShadowCaster,
    ));
    let at = 20.;
    let apron = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "asphalt_04.png", false)),
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(3., 7.)),
        base_color: Color::srgb(0.64, 0.65, 0.62),
        reflectance: 0.16,
        ..default()
    });
    c.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(10., 27.))),
        MeshMaterial3d(apron),
        Transform::from_translation(pos(t, at, -12., 0.015))
            .with_rotation(Quat::from_rotation_y(-drive_sim::direction(t, at) as f32)),
    ));

    c.spawn((
        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("alpine/pit-garages.glb"))),
        Transform::from_translation(pos(t, at, -13., 0.)).with_rotation(Quat::from_rotation_y(
            -drive_sim::direction(t, at) as f32 - std::f32::consts::FRAC_PI_2,
        )),
    ));
}

pub fn face_trees(
    camera: Query<&Transform, (With<Camera3d>, Without<Fir>)>,
    mut trees: Query<&mut Transform, With<Fir>>,
) {
    let Ok(cam) = camera.single() else { return };
    for mut tr in &mut trees {
        let d = cam.translation - tr.translation;
        tr.rotation = Quat::from_rotation_y(d.x.atan2(d.z));
    }
}
