//! Preserve the tyre mesh and its texture coordinates. A second UV set locates
//! paint, rubber and water by course station, even where metres per station vary.
use super::{Track, repeat};
use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use drive_sim::{direction, physics::RoadCondition};

pub(crate) type Pavement = ExtendedMaterial<StandardMaterial, Finish>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub(crate) struct Finish {
    #[uniform(100)]
    layout: Vec4,
    #[texture(101)]
    #[sampler(102)]
    wear: Handle<Image>,
}

impl MaterialExtension for Finish {
    fn fragment_shader() -> ShaderRef {
        "shaders/pavement.wesl".into()
    }
}

// Average over the approach and exit. Wrapping the angle avoids a stripe
// crossing the road when the heading passes through ±π.
pub(super) fn racing_line(track: Track, at: f64) -> f32 {
    let radius = if track == Track::Classic { 5. } else { 14. };
    let bend = direction(track, at + radius) - direction(track, at - radius);
    (bend.sin() as f32 * 2.9).clamp(-2.2, 2.2)
}

pub(super) fn materials(
    assets: &AssetServer,
    surfaces: &mut Assets<Pavement>,
    condition: RoadCondition,
    start: f32,
    signed_length: f32,
) -> [Handle<Pavement>; 4] {
    let pbr = |color, normal, packed: Option<&'static str>, tint: Color| StandardMaterial {
        base_color_texture: Some(repeat(assets, color, false)),
        normal_map_texture: Some(repeat(assets, normal, true)),
        metallic_roughness_texture: packed.map(|p| repeat(assets, p, true)),
        occlusion_texture: packed.map(|p| repeat(assets, p, true)),
        perceptual_roughness: 0.96,
        reflectance: 0.27,
        base_color: tint,
        ..default()
    };
    let asphalt = pbr(
        "asphalt_04.ktx2",
        "asphalt_04_nor_gl.ktx2",
        Some("asphalt_04_arm.ktx2"),
        Color::srgb(0.39, 0.43, 0.48),
    );
    let mut cobbles = pbr(
        "cobblestone_01.ktx2",
        "cobblestone_01_nor_gl.ktx2",
        Some("cobblestone_01_arm.ktx2"),
        Color::srgb(0.74, 0.77, 0.80),
    );
    // Cobblestone 01 supplies roughness but no AO. The nearly black red
    // channel in its packed map would block the sky light under every tree.
    cobbles.occlusion_texture = None;
    let frost = frost(assets);
    let kerb = pbr(
        "surfaces/concrete.ktx2",
        "surfaces/concrete_normal.ktx2",
        None,
        Color::WHITE,
    );
    let (main, weather) = match condition {
        RoadCondition::Dry => (asphalt, 0.),
        RoadCondition::Wet => (asphalt, 1.),
        RoadCondition::Gravel => (gravel(assets), 2.),
        RoadCondition::Snow => (frost.clone(), 3.),
        RoadCondition::Ice => (frost.clone(), 4.),
    };
    let wear = repeat(assets, "surfaces/wear.ktx2", true);
    let bases = [main, cobbles, frost, kerb];
    std::array::from_fn(|i| {
        surfaces.add(ExtendedMaterial {
            base: bases[i].clone(),
            extension: Finish {
                layout: Vec4::new(i as f32, weather, start, signed_length),
                wear: wear.clone(),
            },
        })
    })
}

pub(super) fn frost(assets: &AssetServer) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(repeat(assets, "surfaces/snow.ktx2", false)),
        normal_map_texture: Some(repeat(assets, "surfaces/snow_normal.ktx2", true)),
        perceptual_roughness: 0.96,
        reflectance: 0.27,
        ..default()
    }
}

pub(super) fn gravel(assets: &AssetServer) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(repeat(assets, "surfaces/gravel.ktx2", false)),
        normal_map_texture: Some(repeat(assets, "surfaces/gravel_normal.ktx2", true)),
        base_color: Color::srgb(0.64, 0.76, 0.83),
        perceptual_roughness: 0.98,
        reflectance: 0.15,
        ..default()
    }
}
