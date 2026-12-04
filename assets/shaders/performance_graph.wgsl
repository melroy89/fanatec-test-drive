// Both plots read the same 240 frame intervals, oldest to newest.
@group(1) @binding(0) var<storage, read> intervals: array<f32>;
@group(1) @binding(1) var<uniform> fps_plot: u32;

fn sample_height(i: u32) -> f32 {
    if fps_plot == 0u {
        return min(intervals[i] / 50.0, 1.0);
    }
    // A trailing four-frame mean keeps the FPS trace readable at full refresh.
    var total = 0.0;
    var count = 0.0;
    for (var k = 0u; k < 4u && k <= i; k++) {
        let ms = intervals[i - k];
        if ms > 0.0 { total += ms; count += 1.0; }
    }
    return min(1000.0 * count / max(total, 0.001) / 144.0, 1.0);
}

@fragment
fn fragment(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let x = clamp(uv.x * 240.0 - 0.5, 0.0, 239.0);
    let i = u32(x);
    let j = min(i + 1u, 239u);
    let base = vec3<f32>(0.016, 0.026, 0.040);
    if intervals[i] <= 0.0 { return vec4<f32>(base, 1.0); }
    let h = mix(sample_height(i), sample_height(j), fract(x));
    let distance = (1.0 - uv.y) - h;
    let width = max(fwidth(distance), 0.015);
    let line = 1.0 - smoothstep(0.0, width * 1.2, abs(distance));
    let tint = select(select(vec3<f32>(0.12,0.77,0.56), vec3<f32>(1.0,0.29,0.10), h > 0.5),
                      vec3<f32>(0.24,0.48,1.0), fps_plot != 0u);
    return vec4<f32>(mix(base, tint, max(line, select(0.0, 0.24, distance < 0.0))), 1.0);
}
