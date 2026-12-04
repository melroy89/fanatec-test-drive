use super::*;
use drive_sim::scenery;
use std::f32::consts::TAU;

pub(super) fn trees(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    t: Track,
) {
    let crowns = [0, 1, 2].map(|mesh| {
        assets.load(
            GltfAssetLabel::Primitive { mesh, primitive: 0 }.from_asset("alpine/fir-crowns.glb"),
        )
    });
    let trunk = meshes.add(Cone::new(1., 1.).mesh().resolution(10));
    let bark = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "alpine/bark.ktx2", false)),
        perceptual_roughness: 0.94,
        ..default()
    });
    let foliage = mats.add(StandardMaterial {
        base_color_texture: Some(assets.load("alpine/bough.ktx2")),
        base_color: Color::srgb(0.80, 0.91, 0.78),
        alpha_mode: AlphaMode::Mask(0.48),
        perceptual_roughness: 0.96,
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    for tree in scenery::forest(t) {
        let base = Vec3::from_array(tree.base.map(|v| v as f32));
        let height = tree.height as f32;
        let radius = tree.radius() as f32;
        c.spawn((
            Mesh3d(trunk.clone()),
            MeshMaterial3d(bark.clone()),
            Transform::from_translation(base + Vec3::Y * height * 0.5)
                .with_scale(Vec3::new(radius, height, radius)),
        ));
        c.spawn((
            Mesh3d(crowns[tree.variant].clone()),
            MeshMaterial3d(foliage.clone()),
            Transform::from_translation(base)
                .with_scale(Vec3::splat(height))
                .with_rotation(Quat::from_rotation_y(tree.yaw as f32)),
        ));
    }
}

pub(super) fn furniture(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    t: Track,
) {
    let cube = meshes.add(Cuboid::default());
    let concrete = mats.add(Color::srgb(0.62, 0.61, 0.57));
    let steel = mats.add(Color::srgb(0.31, 0.35, 0.37));
    for post in scenery::guardrail_posts(t) {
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
