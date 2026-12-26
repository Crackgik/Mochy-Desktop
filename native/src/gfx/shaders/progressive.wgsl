// the phone's variable blur, one separable pass whose radius grows along the box (max * t^2), and taps past the picture get no weight

// pairs of pixels read on each side, enough for 32 px of sigma, and past that the band leans on a pre-blur
const MAX_PAIRS: i32 = 48;

struct Params {
    dst: vec4<f32>,
    target_size: vec4<f32>,
    // the band picture inside its texture, x0 y0 x1 y1
    src: vec4<f32>,
    // texture size, then the pass direction
    tex: vec4<f32>,
    // the band's place in the whole blur (band pixels), then the whole blur's size (band pixels)
    band: vec4<f32>,
    // max radius (band pixels), grow down, across, ramp
    blur: vec4<f32>,
    // blur already in the picture (pre sigma)
    misc: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = params.dst.xy + params.dst.zw * corner;
    var out: VOut;
    out.pos = vec4<f32>(p / params.target_size.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    out.p = p;
    return out;
}

fn fetch(q: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(tex, samp, (q + params.src.xy) / params.tex.xy, 0.0);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let p = in.p - params.dst.xy;
    let size = params.src.zw - params.src.xy;
    let g = (p + params.band.xy) / params.band.zw;
    var along = clamp(mix(g.y, g.x, params.blur.z), 0.0, 1.0);
    if (params.blur.y < 0.5) {
        along = 1.0 - along;
    }
    let t = clamp(along / params.blur.w, 0.0, 1.0);
    let r = params.blur.x * t * t;
    let sigma = 0.57735 * r + 0.5;
    let pre = params.misc.x;
    // the half pixel every blur starts with is taken off again, so the sharp end eases in instead of jumping to a soft one
    let rest = sigma * sigma - 0.25 - pre * pre;
    if (rest < 0.01) {
        return fetch(p);
    }
    let n = clamp(i32(ceil(1.5 * sqrt(rest))), 1, MAX_PAIRS);
    // the weights of a gaussian one pixel after the other, two multiplies each instead of an exp in the loop
    let falloff = 0.5 / rest;
    let decay = exp(-2.0 * falloff);
    var step_mul = exp(-falloff);
    var g_w = 1.0;
    var sum = fetch(p);
    var total = 1.0;
    for (var i = 0; i < n; i++) {
        let near = g_w * step_mul;
        step_mul *= decay;
        let far = near * step_mul;
        step_mul *= decay;
        g_w = far;
        // one bilinear read between two pixels takes both in at their own weights, so none is skipped
        let pair = near + far;
        let reach = params.tex.zw * (f32(2 * i + 1) + far / max(pair, 1e-12));
        let q1 = p + reach;
        let q2 = p - reach;
        let in1 = step(0.0, q1.x) * step(q1.x, size.x) * step(0.0, q1.y) * step(q1.y, size.y);
        let in2 = step(0.0, q2.x) * step(q2.x, size.x) * step(0.0, q2.y) * step(q2.y, size.y);
        let w1 = pair * in1;
        let w2 = pair * in2;
        sum += fetch(q1) * w1 + fetch(q2) * w2;
        total += w1 + w2;
    }
    return sum / max(total, 0.0001);
}
