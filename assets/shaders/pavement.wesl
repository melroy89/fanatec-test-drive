// Track coordinates are shared across adjacent material bands. Paint, tyre
// deposits and water consequently follow bends and the raised cobble geometry.
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

// Surface index, condition, distance to grid, course length (negative on open lanes).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> course: vec4f;
// Low-frequency stains, aggregate, fracture lines and directional wear.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var wear: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var wear_sampler: sampler;

fn stripe(distance: f32, radius: f32, aa: f32) -> f32 {
    return min(2. * radius / aa, saturate(0.5 + (radius - abs(distance)) / aa));
}

// Staggered grid boxes use open backs, a short axle line and a white nose bar.
fn grid_box(x: f32, y: f32, aa: vec2f) -> f32 {
    let edge = abs(abs(x) - 2.64);
    let at = fract((y + select(0., -3.1, x > 0.)) / 9.) * 9. - 4.5;
    let nose = stripe(at, 0.058, aa.y) * stripe(edge, 1.26, aa.x);
    let sides = stripe(edge - 1.21, 0.05, aa.x) * stripe(at + 0.65, 0.67, aa.y);
    let mark = stripe(at - 0.25, 0.04, aa.y) * stripe(edge, 0.33, aa.x);
    return max(mark, max(nose, sides));
}

@fragment
fn fragment(v: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var p = pbr_input_from_standard_material(v, front);
    let world = v.world_position.xz;
    let kind = u32(course.x);
    let condition = u32(course.y);
    let station = v.uv_b.x;
    let x = v.uv.x * 3.;
    let y = v.uv.y * 3. - course.z;
    let aa = max(fwidth(vec2f(x, y)), vec2f(0.002));
    let mottling = textureSample(wear, wear_sampler, world * 0.117);
    let details = textureSample(wear, wear_sampler, world * 0.58);
    let tread = textureSample(wear, wear_sampler, vec2f(x * 0.86, y * 0.070));
    let grit = details.g - 0.5;
    let patina = 0.82 + mottling.r * 0.34 + grit * 0.24;
    let offset = x - v.uv_b.y - (mottling.r - 0.5) * 0.29;
    let line = 1. - smoothstep(0.5, 2.60, abs(offset));
    let grooves = 1. - smoothstep(0.08, 0.72, abs(abs(offset) - 0.80));
    let rubber = saturate((0.42 * line + 0.58 * grooves) * (0.32 + tread.a + tread.r * 0.44));
    let edge = smoothstep(4.5, 5.65, abs(x) + 0.23 * grit);
    let wet = condition == 1u;
    let snow = condition == 3u;
    let ice = kind == 2u || (condition == 4u && kind == 0u);
    var albedo = p.material.base_color.rgb * patina;
    var roughness = p.material.perceptual_roughness;
    if ice {
        let frost = smoothstep(0.26, 0.77, mottling.r + grit * 0.25 - rubber * 0.1);
        albedo = mix(vec3f(0.044, 0.089, 0.125), vec3f(0.29, 0.41, 0.49), frost);
        albedo += vec3f(0.28) * details.b;
        roughness = 0.08 + 0.28 * frost;
        p.N = normalize(mix(v.world_normal, p.N, 0.035 + 0.12 * frost));
        p.material.reflectance = vec3f(0.51);
    } else if kind == 3u {
        let red = 0.5 + 0.5 * clamp(sin(y * 2.44) / aa.y, -1., 1.);
        let enamel = mix(vec3f(0.72, 0.74, 0.70), vec3f(0.60, 0.024, 0.015), red);
        let abrasion = smoothstep(0.58, 0.80, details.g + 0.22 * tread.a);
        albedo = mix(enamel * (0.66 + 2.5 * albedo.r), albedo, abrasion * 0.7);
        roughness = 0.61 + grit * 0.36;
    } else if snow && kind == 0u {
        albedo *= 1.05 - rubber * 0.57;
        roughness = 0.84 - 0.23 * rubber;
    } else {
        // Fresh sealant along the paver joint and years of rubber on the line.
        let seam = stripe(abs(x + 0.016 * grit) - 3.58, 0.014, aa.x);
        let cracks = mottling.b * smoothstep(0.45, 0.68, details.r);
        let patches = smoothstep(0.30, 0.34, mottling.r);
        let deposit = (0.28 + 0.26 * tread.a) * rubber;
        if kind == 0u && condition != 2u {
            albedo *= (0.81 + 0.19 * patches) * (1. - seam * 0.41 - cracks * 0.47);
            albedo += vec3f(0.011, 0.009, 0.007) * edge * (0.45 + tread.g);
        }
        albedo *= 1. - deposit;
        roughness = clamp(roughness + 0.08 - 0.24 * rubber + grit * 0.13, 0.46, 1.);
    }

    // Snow settles between stones and on the shoulders of the kerbs. Leave
    // enough exposed surface for the driver to recognise each change in grip.
    if snow && kind != 0u {
        let packed = smoothstep(0.10, 0.63, mottling.r + 0.30 * grit + edge * 0.18 - rubber * 0.21);
        let fill = select(0.34 + 0.61 * packed, 0.24 + 0.42 * packed, kind == 3u);
        albedo = mix(albedo, vec3f(0.65, 0.68, 0.71) * patina * (1. - rubber * 0.45), fill);
        p.N = normalize(mix(p.N, v.world_normal, fill * 0.72));
        roughness = mix(roughness, 0.83, fill);
    }
    // Paint directly on the surface, including the crest of every cobble.
    let white = vec3f(0.77, 0.79, 0.74);
    let distance = select(y, abs(course.w) - y, course.w < 0. && y > abs(course.w) - 2.);
    let board = stripe(distance - 0.55, 0.55, aa.y) * stripe(x, 5.13, aa.x);
    let checks = sin((x + 5.13) * 6.12395) * sin(distance * 5.71199);
    let checker = mix(vec3f(0.009, 0.012, 0.015), white, smoothstep(-aa.y, aa.y, checks));
    let line_mask = stripe(abs(x) - 5.32, 0.075, aa.x);
    let before = select(y - course.w, y, course.w < 0. || y < 32.);
    let boxes = grid_box(x, before, aa) * stripe(before + 2.5, 23.5, aa.y) * smoothstep(1.3, 1.6, abs(before));
    let chips = saturate(0.88 + 0.29 * grit - 0.26 * rubber - 0.20 * details.b);
    if kind != 3u {
        let coverage = select(1., 0.44, snow);
        albedo = mix(albedo, checker, board * chips * coverage);
        albedo = mix(albedo, white, max(line_mask, boxes * 0.82) * chips * coverage);
    }
    if wet && !ice {
        // The wet physics model alternates grip every 13 course stations.
        let soaked = u32(max(0., station) / 13.) % 3u == 1u;
        let water = mottling.r + grit * 0.13 + edge * 0.13 - rubber * 0.19;
        let pool = smoothstep(0.51, 0.58, water + select(-0.15, 0.09, soaked));
        albedo *= 0.64 - pool * 0.34;
        roughness = mix(roughness * 0.59, 0.095 + 0.045 * details.r, pool);
        p.N = normalize(mix(p.N, v.world_normal, pool * 0.93));
        p.material.reflectance = vec3f(0.40 + pool * 0.12);
    }
    p.material.base_color = vec4f(albedo, 1.);
    p.material.perceptual_roughness = roughness;
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(p, apply_pbr_lighting(p));
    return out;
}
