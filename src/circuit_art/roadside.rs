use super::*;
use drive_sim::scenery;
use std::f32::consts::TAU;

pub(super) fn furniture(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    t: Track,
    version: u32,
) {
    let cube = meshes.add(Cuboid::default());
    let concrete = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "surfaces/concrete.ktx2", false)),
        base_color: Color::srgb(0.93, 0.98, 1.),
        perceptual_roughness: 0.91,
        ..default()
    });
    let steel = mats.add(Color::srgb(0.31, 0.35, 0.37));
    for post in scenery::guardrail_posts(t, version) {
        c.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(steel.clone()),
            Transform::from_translation(Vec3::from_array(post.center.map(|v| v as f32)))
                .with_rotation(Quat::from_rotation_y(post.yaw as f32))
                .with_scale(Vec3::from_array(post.size.map(|v| v as f32))),
        ));
    }
    let wire = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "alpine/mesh.ktx2", false)),
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(5., 3.)),
        alpha_mode: AlphaMode::Mask(0.23),
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    let panel = meshes.add(Rectangle::default());
    for fence in scenery::fences(t) {
        let b = fence.footing;
        let center = Vec3::from_array(b.center.map(|v| v as f32));
        let rotation = Quat::from_rotation_y(b.yaw as f32);
        let dims = Vec3::from_array(b.size.map(|v| v as f32));
        let h = scenery::FENCE_HEIGHT as f32 - dims.y;
        let top = center + Vec3::Y * (dims.y + h) * 0.5;
        let mut beam = |pos, size, mat: &Handle<StandardMaterial>| {
            c.spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(pos)
                    .with_rotation(rotation)
                    .with_scale(size),
            ));
        };
        beam(center, dims, &concrete);
        beam(
            top + rotation * Vec3::Z * dims.z * 0.5,
            Vec3::new(0.08, h, 0.08),
            &steel,
        );
        beam(
            top + Vec3::Y * h * 0.5,
            Vec3::new(0.06, 0.06, dims.z),
            &steel,
        );
        c.spawn((
            Mesh3d(panel.clone()),
            MeshMaterial3d(wire.clone()),
            Transform::from_translation(top)
                .with_rotation(rotation * Quat::from_rotation_y(TAU / 4.))
                .with_scale(Vec3::new(dims.z, h, 1.)),
        ));
    }
    for hut in scenery::huts(t) {
        let [x, _, z] = hut.center;
        c.spawn((
            WorldAssetRoot(
                assets.load(GltfAssetLabel::Scene(0).from_asset("alpine/marshal-post.glb")),
            ),
            Transform::from_xyz(x as f32, 0., z as f32)
                .with_rotation(Quat::from_rotation_y(hut.yaw as f32)),
        ));
    }
}

// Folded steel uses the same four corners and end caps as the collision
// volume. Both ridges touch the inner edge. The trough retreats by 65 mm.
pub(super) fn rails(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    t: Track,
    version: u32,
) {
    let mut rail = Batch::default();
    let metal = Vec3::new(0.39, 0.44, 0.48);
    let folds = [
        (0., 0.),
        (0.038, 0.24),
        (0.14, 0.),
        (0.32, 0.),
        (0.46, 0.325),
        (0.54, 0.325),
        (0.68, 0.),
        (0.86, 0.),
        (0.962, 0.24),
        (1., 0.),
    ];
    for side in [-1., 1.] {
        let src = geometry::rail_mesh(t, side, version);
        for pair in src.triangles.chunks_exact(2) {
            let [a, b, d] = pair[0];
            let point = |i: u32| Vec3::from_array(src.vertices[i as usize].map(|v| v as f32));
            let quad = [point(a), point(b), point(d), point(pair[1][1])];
            if a % 4 == 0 && b == a + 1 && d == a + 4 {
                let profile = |i, (v, depth): (f32, f32)| {
                    point(i).lerp(point(i + 1), v) + (point(i + 2) - point(i)) * depth
                };
                for fold in folds.windows(2) {
                    let [lo, hi] = [fold[0], fold[1]];
                    let shade = 1. - (lo.1 + hi.1) * 0.56;
                    rail.face(
                        [
                            profile(a, lo),
                            profile(a, hi),
                            profile(d, lo),
                            profile(d, hi),
                        ],
                        metal * shade,
                        [0., 0., 1., 1.],
                    );
                }
            } else {
                rail.face(quad, metal, [0., 0., 1., 1.]);
            }
        }
    }
    rail.spawn(
        c,
        meshes,
        mats.add(StandardMaterial {
            metallic: 0.72,
            perceptual_roughness: 0.37,
            cull_mode: None,
            double_sided: true,
            ..default()
        }),
        Transform::default(),
    );
}
