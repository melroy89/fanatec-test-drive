// Camera-centred enclosure. Sampling by world direction keeps the landscape
// locked to the circuit while the chase and inspection cameras turn.
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{view,globals},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var panorama: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cloud: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var cloud_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> weather: vec4f;

@fragment
fn fragment(v: VertexOutput) -> FragmentOutput {
    let dir = normalize(v.world_position.xyz - view.world_position);
    let sample = textureSample(panorama, sky_sampler, dir * vec3f(1., 1., -1.)).rgb;
    let cover = weather.w;
    let horizon = exp(-max(0., dir.y) * mix(11., 6., cover));
    var sky = sample * view.exposure * mix(1550., 1060., cover);
    if cover > 0. {
        // Use the seamless, low frequency noise channel for two strata.
        let uv = dir.xz * (0.25 / max(0.18, dir.y + 0.22));
        let wind = vec2f(3., 1.) * (globals.time / 3600.);
        let deck = textureSample(cloud, cloud_sampler, uv + wind).r;
        let edge = textureSample(cloud, cloud_sampler, uv * 2.7 + wind * 2.).r;
        let density = smoothstep(0.12, 0.9, deck * 0.74 + 0.26 * edge);
        let clouds = mix(vec3f(0.36, 0.44, 0.55), vec3f(0.94, 1.01, 1.09), density);
        let luma = dot(sky, vec3f(0.2126, 0.7152, 0.0722));
        let air = saturate((sample.b - sample.r) * 3.5 + smoothstep(0.42, 0.68, sample.r));
        sky = mix(sky, luma * vec3f(0.82, 0.94, 1.12), 0.74 * cover);
        sky = mix(sky, clouds, cover * smoothstep(0.04, 0.23, dir.y) * (0.46 + 0.54 * air));
    }
    let mist = mix(0.58, 0.95, cover) * horizon + 0.12 * cover;
    var out: FragmentOutput;
    out.color = vec4f(mix(sky, weather.xyz, saturate(mist)), 1.);
    return out;
}
