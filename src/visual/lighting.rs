//! Match distant haze, sky and reflection lighting to the simulated surface.
use bevy::{prelude::*, render::render_resource::AsBindGroup, shader::ShaderRef};
use drive_sim::physics::RoadCondition;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(super) struct Sky {
    #[texture(0, dimension = "cube")]
    #[sampler(1)]
    panorama: Handle<Image>,
    #[texture(2)]
    #[sampler(3)]
    cloud: Handle<Image>,
    #[uniform(4)]
    weather: Vec4,
}

impl Material for Sky {
    fn fragment_shader() -> ShaderRef {
        "shaders/sky.wesl".into()
    }
}

pub(super) fn setup(
    c: &mut Commands,
    assets: &AssetServer,
    meshes: &mut Assets<Mesh>,
    skies: &mut Assets<Sky>,
    road: RoadCondition,
) {
    use bevy::{
        light::CascadeShadowConfigBuilder,
        post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
        render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection, Tonemapping},
    };
    let overcast = matches!(
        road,
        RoadCondition::Wet | RoadCondition::Snow | RoadCondition::Ice
    );
    let cover = match road {
        RoadCondition::Wet => 0.96,
        RoadCondition::Ice => 0.63,
        RoadCondition::Snow => 0.88,
        _ => 0.,
    };
    let haze = if overcast {
        LinearRgba::rgb(0.39, 0.48, 0.57)
    } else {
        LinearRgba::rgb(0.32, 0.42, 0.53)
    };
    c.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.71, 0.81, 1.),
        brightness: 85.,
        ..default()
    });
    c.spawn((
        DirectionalLight {
            illuminance: if overcast { 3900. } else { 12400. },
            color: if overcast {
                Color::srgb(0.92, 0.96, 1.)
            } else {
                Color::srgb(1., 0.90, 0.75)
            },
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 12.,
            maximum_distance: 112.,
            ..default()
        }
        .build(),
        Transform::from_xyz(-43., 51., -65.).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    c.spawn((
        Camera3d::default(),
        Tonemapping::TonyMcMapface,
        bevy::anti_alias::smaa::Smaa::default(),
        ColorGrading {
            global: ColorGradingGlobal {
                post_saturation: if overcast { 0.99 } else { 1.09 },
                exposure: 0.16,
                ..default()
            },
            shadows: ColorGradingSection {
                contrast: 1.022,
                saturation: 0.92,
                ..default()
            },
            midtones: ColorGradingSection {
                contrast: 1.025,
                ..default()
            },
            ..default()
        },
        Bloom {
            intensity: 0.10,
            low_frequency_boost: 0.18,
            prefilter: BloomPrefilter {
                threshold: 1.,
                threshold_softness: 0.4,
            },
            composite_mode: BloomCompositeMode::Additive,
            ..Bloom::NATURAL
        },
        bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening {
            sharpening_strength: 0.26,
            ..default()
        },
        Msaa::Sample4,
        children![(
            bevy::light::NotShadowCaster,
            Mesh3d(
                meshes.add(
                    Mesh::from(Cuboid::new(1500., 1500., 1500.))
                        .with_inverted_winding()
                        .expect("cuboid has indexed triangles")
                )
            ),
            MeshMaterial3d(skies.add(Sky {
                panorama: assets.load("alpine/sky.ktx2"),
                cloud: crate::circuit_art::repeat(assets, "surfaces/wear.ktx2", true),
                weather: Vec4::new(haze.red, haze.green, haze.blue, cover),
            })),
        )],
        // Sample prefiltered Lambertian and GGX probes instead of
        // convolving all six 2048px faces again on every frame.
        EnvironmentMapLight {
            diffuse_map: assets.load("alpine/irradiance.ktx2"),
            specular_map: assets.load("alpine/radiance.ktx2"),
            intensity: if overcast { 1650. } else { 1450. },
            ..default()
        },
        DistanceFog {
            color: haze.with_alpha(if overcast { 0.90 } else { 0.67 }).into(),
            // Keep haze continuous across the last shadow cascade. Sun scattering
            // here washed distant crowns into bright silhouettes against the sky.
            directional_light_color: Color::NONE,
            directional_light_exponent: 8.,
            falloff: FogFalloff::ExponentialSquared {
                density: 0.0027 + 0.0021 * cover,
            },
        },
        Transform::default(),
    ));
}
