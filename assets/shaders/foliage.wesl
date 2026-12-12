import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> layer: vec4f;

@fragment
fn fragment(v: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var p = pbr_input_from_standard_material(v, front);
    var base = p.material.base_color;
    // Thin only the grass blades at distance. Ordered screen-space fades
    // and hardware alpha-to-coverage can both create a visible dot matrix.
    if layer.y > 0. {
        let d = distance(v.world_position.xyz, view.world_position);
        base.a -= (1.01 - p.material.alpha_cutoff) * smoothstep(layer.x, layer.y, d);
    }
    let needles = base.rgb;
    if layer.z > 0. {
        let dust = smoothstep(0.038, 0.125, base.g) * smoothstep(0.08, 0.72, p.N.y);
        base = vec4f(mix(base.rgb, vec3f(0.67, 0.75, 0.81), dust * layer.z), base.a);
    }
    p.material.base_color = alpha_discard(p.material.flags, p.material.alpha_cutoff, base);
    var out: FragmentOutput;
    // Backlit needle clusters transmit diffuse sky light. Apply this before fog
    // and use the original foliage tint so snow and grass receive no extra glow.
    let lit = apply_pbr_lighting(p);
    let scatter = layer.w * sqrt(max(vec3f(0.), needles)) * 0.215;
    let fill = scatter * (1. - smoothstep(0.01, 0.14, lit.g));
    out.color = main_pass_post_lighting_processing(p, vec4f(lit.rgb + fill, lit.a));
    return out;
}
