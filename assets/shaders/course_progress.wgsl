// The mask stores distance along the course in red, line coverage in alpha.
@group(1) @binding(0) var route: texture_2d<f32>;
@group(1) @binding(1) var route_sampler: sampler;
@group(1) @binding(2) var<uniform> progress: f32;
@group(1) @binding(3) var<uniform> ink: vec4<f32>;

@fragment
fn fragment(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let point = textureSample(route, route_sampler, uv);
    // Compare against premultiplied distance so antialiased edges follow the centreline.
    let covered = point.r < progress * point.a;
    return vec4<f32>(ink.rgb, select(0.0, point.a, covered));
}
