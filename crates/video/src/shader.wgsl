struct Layer {
    dst: vec4<f32>,
    uv: vec4<f32>,
    opacity: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var<uniform> layer: Layer;

struct Varying {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// dst is x0, y0, x1, y1 and uv is u0, v0, u1, v1, both with the origin at the top left.
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Varying {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[index];
    let p = mix(layer.dst.xy, layer.dst.zw, c);
    var out: Varying;
    out.position = vec4<f32>(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    out.uv = mix(layer.uv.xy, layer.uv.zw, c);
    return out;
}

@fragment
fn fs_main(in: Varying) -> @location(0) vec4<f32> {
    return textureSampleLevel(source, smp, in.uv, 0.0) * layer.opacity.x;
}
