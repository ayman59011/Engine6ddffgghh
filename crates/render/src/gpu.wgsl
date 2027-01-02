// Works on pictures of packed RGBA bytes, premultiplied, just as the processor does.
struct Params {
    // Width and height of what is read, then of what is written.
    size: vec4<u32>,
    // What to do, then whole numbers for it.
    op: vec4<u32>,
    f: array<vec4<f32>, 4>,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> src: array<u32>;
@group(0) @binding(2) var<storage, read_write> dst: array<u32>;
@group(0) @binding(3) var<storage, read> table: array<f32>;

fn bytes(v: u32) -> vec4<u32> {
    return vec4(v & 255u, (v >> 8u) & 255u, (v >> 16u) & 255u, v >> 24u);
}
fn pack(v: vec4<u32>) -> u32 {
    return v.x | (v.y << 8u) | (v.z << 16u) | (v.w << 24u);
}
fn colours(v: u32) -> vec4<f32> {
    return vec4<f32>(bytes(v));
}
// Rounded to the nearest step.
fn steps(v: vec4<f32>) -> u32 {
    return pack(vec4<u32>(clamp(v, vec4(0.0), vec4(255.0)) + 0.5));
}

// A box blur of each row, written turned. One thread goes along a row with a running sum.
@compute @workgroup_size(16)
fn rows(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = p.size.x;
    let h = p.size.y;
    let y = id.x;
    if y >= h { return; }
    let r = p.op.y;
    let n = 2u * r + 1u;
    var sum = vec4(n / 2u);
    for (var x = 0u; x <= min(r, w - 1u); x++) { sum += bytes(src[y * w + x]); }
    for (var x = 0u; x < w; x++) {
        dst[x * h + y] = pack(sum / n);
        if x + r + 1u < w { sum += bytes(src[y * w + x + r + 1u]); }
        if x >= r { sum -= bytes(src[y * w + x - r]); }
    }
}

fn grey(c: vec3<f32>) -> f32 { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

fn entry(i: u32) -> vec3<f32> { return vec3(table[i * 3u], table[i * 3u + 1u], table[i * 3u + 2u]); }

fn curve(i: u32, part: f32) -> f32 { return table[i] + (table[i + 1u] - table[i]) * part; }

// The same effects and numbers as in effects.rs.
@compute @workgroup_size(8, 8)
fn pixels(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = p.size.x;
    let h = p.size.y;
    let out = p.size.zw;
    if id.x >= out.x || id.y >= out.y { return; }
    let to = id.y * out.x + id.x;
    let k = p.f[0];
    switch p.op.x {
        // A flat colour.
        case 0u: { dst[to] = p.op.y; return; }
        // With room around it.
        case 1u: {
            let at = id.xy - vec2(p.op.y);
            let inside = id.x >= p.op.y && id.y >= p.op.y && at.x < w && at.y < h;
            if inside { dst[to] = src[at.y * w + at.x]; } else { dst[to] = 0u; }
            return;
        }
        // The bright parts, for a glow.
        case 2u: {
            let c = bytes(src[to]);
            let bright = clamp((f32(c.x + c.y + c.z) / 765.0 - 0.35) / 0.4, 0.0, 1.0);
            dst[to] = pack(vec4<u32>(vec4<f32>(c) * bright));
            return;
        }
        // The picture under its glow, which is in `dst`.
        case 3u: {
            let at = id.xy - vec2(p.op.y);
            var a = vec4(0.0);
            if id.x >= p.op.y && id.y >= p.op.y && at.x < w && at.y < h { a = colours(src[at.y * w + at.x]); }
            let light = min(colours(dst[to]) * k.x, vec4(255.0));
            let v = vec4<u32>(a + light * (1.0 - a / 255.0) + 0.5);
            dst[to] = pack(vec4(min(v.xyz, vec3(v.w)), v.w));
            return;
        }
        // Sharper.
        case 4u: {
            let c = colours(src[to]);
            let left = colours(src[id.y * w + max(id.x, 1u) - 1u]);
            let right = colours(src[id.y * w + min(id.x + 1u, w - 1u)]);
            let up = colours(src[(max(id.y, 1u) - 1u) * w + id.x]);
            let down = colours(src[min(id.y + 1u, h - 1u) * w + id.x]);
            let around = (left + right + up + down) / 4.0;
            let v = clamp(c + (c - around) * k.x * 3.0, vec4(0.0), vec4(c.w));
            dst[to] = pack(vec4(vec3<u32>(v.xyz), u32(c.w)));
            return;
        }
        // Red from one side and blue from the other.
        case 5u: {
            let by = bitcast<i32>(p.op.y);
            let x = vec2(i32(id.x) - by, i32(id.x) + by);
            let at = vec2<u32>(clamp(x, vec2(0), vec2(i32(w) - 1))) + id.y * w;
            var c = bytes(src[to]);
            c.x = bytes(src[at.x]).x;
            c.z = bytes(src[at.y]).z;
            c.w = max(c.w, max(c.x, c.z));
            dst[to] = pack(c);
            return;
        }
        // Blocks.
        case 6u: {
            let b = p.op.y;
            let at = min(id.xy / b * b + b / 2u, vec2(w, h) - 1u);
            dst[to] = src[at.y * w + at.x];
            return;
        }
        default: {}
    }
    let px = colours(src[to]);
    if px.w == 0.0 { dst[to] = 0u; return; }
    var alpha = px.w / 255.0;
    var c = px.xyz / px.w;
    switch p.op.x {
        case 10u: { c += k.x; }
        case 11u: { c = (c - 0.5) * (1.0 + k.x) + 0.5; }
        case 12u: { let g = grey(c); c = g + (c - g) * (1.0 + k.x); }
        case 13u: { c = 1.0 - c; }
        case 14u: { c += (p.f[1].xyz - c) * clamp(k.x, 0.0, 1.0); }
        case 15u: {
            let d = length(c - p.f[1].xyz) / sqrt(3.0);
            alpha *= clamp((d - k.x) / 0.08, 0.0, 1.0);
        }
        case 16u: { let g = grey(c); c += (vec3(1.2, 1.0, 0.8) * g - c) * clamp(k.x, 0.0, 1.0); }
        case 17u: {
            let mean = (c.x + c.y + c.z) / 3.0;
            c = mean + (c - mean) * k.y + (c.zxy - c.yzx) * k.x / sqrt(3.0);
        }
        case 18u: { c.x += k.x * 0.2; c.z -= k.x * 0.2; }
        case 19u: {
            let at = vec2<f32>(id.xy) / vec2<f32>(p.size.xy) - 0.5;
            c *= 1.0 - clamp(k.x, 0.0, 1.0) * clamp(dot(at, at) * 2.0, 0.0, 1.0);
        }
        case 20u: {
            let v = clamp(c, vec3(0.0), vec3(1.0));
            let low = (1.0 - v) * (1.0 - v) * (1.0 - v) * sqrt(v);
            c = v + low * k.x * 0.8 + v * (1.0 - v) * 4.0 * k.y * 0.35 + v * v * v * k.z * 0.5;
        }
        // A curve for each colour.
        case 21u: {
            let at = min(c * 255.0, vec3(255.0));
            let i = min(vec3<u32>(at), vec3(254u));
            let part = at - vec3<f32>(i);
            // Without a loop, as DirectX does not write to a place in a vector by its number.
            c = vec3(curve(i.x, part.x), curve(256u + i.y, part.y), curve(512u + i.z, part.z));
        }
        // A table of colours, mixed from the eight nearest.
        case 22u: {
            let n = p.op.y;
            let at = clamp((c - p.f[1].xyz) / p.f[2].xyz, vec3(0.0), vec3(1.0)) * f32(n - 1u);
            let low = min(vec3<u32>(at), vec3(n - 2u));
            let part = at - vec3<f32>(low);
            var made = vec3(0.0);
            for (var corner = 0u; corner < 8u; corner++) {
                let up = vec3(corner & 1u, (corner >> 1u) & 1u, corner >> 2u);
                let share = select(1.0 - part, part, up == vec3(1u));
                made += entry(dot(low + up, vec3(1u, n, n * n))) * share.x * share.y * share.z;
            }
            c += (made - c) * clamp(k.x, 0.0, 1.0);
        }
        default: {}
    }
    dst[to] = steps(vec4(clamp(c, vec3(0.0), vec3(1.0)) * alpha * 255.0, alpha * 255.0));
}

fn pixel(x: i32, y: i32) -> vec4<f32> {
    return colours(src[u32(y) * p.size.x + u32(x)]);
}
// Between four pixels; outside the picture its edge goes on.
fn mixed(at: vec2<f32>) -> vec4<f32> {
    let low = floor(at - 0.5);
    let k = at - 0.5 - low;
    let last = vec2<i32>(p.size.xy) - 1;
    let a = clamp(vec2<i32>(low), vec2(0), last);
    let b = clamp(vec2<i32>(low) + 1, vec2(0), last);
    return mix(mix(pixel(a.x, a.y), pixel(b.x, a.y), k.x), mix(pixel(a.x, b.y), pixel(b.x, b.y), k.x), k.y);
}
fn or_none(x: i32, y: i32) -> vec4<f32> {
    if x < 0 || y < 0 || x >= i32(p.size.x) || y >= i32(p.size.y) { return vec4(0.0); }
    return pixel(x, y);
}
// Between four pixels; outside the picture there is nothing.
fn alone(at: vec2<f32>) -> vec4<f32> {
    let low = floor(at - 0.5);
    let k = at - 0.5 - low;
    let i = vec2<i32>(low);
    return mix(
        mix(or_none(i.x, i.y), or_none(i.x + 1, i.y), k.x),
        mix(or_none(i.x, i.y + 1), or_none(i.x + 1, i.y + 1), k.x),
        k.y,
    );
}

fn light_of(c: vec3<f32>) -> f32 { return dot(c, vec3(0.3, 0.59, 0.11)); }
fn least(c: vec3<f32>) -> f32 { return min(c.x, min(c.y, c.z)); }
fn most(c: vec3<f32>) -> f32 { return max(c.x, max(c.y, c.z)); }

fn with_saturation(c: vec3<f32>, s: f32) -> vec3<f32> {
    let low = least(c);
    let high = most(c);
    if high <= low { return vec3(0.0); }
    return (c - low) * s / (high - low);
}

fn with_light(c: vec3<f32>, l: f32, whole: f32) -> vec3<f32> {
    var v = c + (l - light_of(c));
    let low = least(v);
    let high = most(v);
    if low < 0.0 { v = l + (v - l) * l / max(l - low, 1e-6); }
    if high > whole { v = l + (v - l) * (whole - l) / max(high - l, 1e-6); }
    return v;
}

// What two colours give where both are, each already multiplied by how much it shows.
fn together(way: u32, s: vec4<f32>, d: vec4<f32>) -> vec3<f32> {
    let whole = s.w * d.w;
    let a = s.xyz * d.w;
    let b = d.xyz * s.w;
    switch way {
        case 5u: { return min(a, b); }
        case 6u: { return max(a, b); }
        case 7u: {
            let more = whole * min(vec3(1.0), b / max(whole - a, vec3(1e-6)));
            return select(select(more, vec3(whole), s.xyz >= vec3(s.w)), vec3(0.0), d.xyz <= vec3(0.0));
        }
        case 8u: {
            let less = whole - min(vec3(whole), (whole - b) * s.w / max(s.xyz, vec3(1e-6)));
            return select(select(less, vec3(0.0), s.xyz <= vec3(0.0)), vec3(whole), d.xyz >= vec3(d.w));
        }
        case 9u: {
            let dark = 2.0 * s.xyz * d.xyz;
            let bright = whole - 2.0 * (d.w - d.xyz) * (s.w - s.xyz);
            return select(bright, dark, 2.0 * s.xyz <= vec3(s.w));
        }
        case 10u: {
            let m = d.xyz / max(d.w, 1e-6);
            let twice = 2.0 * s.xyz - s.w;
            let root = select(sqrt(m), ((16.0 * m - 12.0) * m + 4.0) * m, m <= vec3(0.25));
            let dark = d.xyz * (s.w + twice * (1.0 - m));
            return select(b + d.w * twice * (root - m), dark, twice <= vec3(0.0));
        }
        case 11u: { return abs(a - b); }
        case 12u: { return a + b - 2.0 * s.xyz * d.xyz; }
        case 13u: { return with_light(with_saturation(a, most(b) - least(b)), light_of(b), whole); }
        case 14u: { return with_light(with_saturation(b, most(a) - least(a)), light_of(b), whole); }
        case 15u: { return with_light(a, light_of(b), whole); }
        default: { return with_light(b, light_of(a), whole); }
    }
}

// Lays a picture on the canvas, which is in `dst`. f[0..3] are rows that lead from the canvas to the picture,
// f[3].x is how much it shows, op.zw where on the canvas this part begins.
@compute @workgroup_size(8, 8)
fn lay(@builtin(global_invocation_id) id: vec3<u32>) {
    let place = id.xy + p.op.zw;
    if place.x >= p.size.z || place.y >= p.size.w { return; }
    let at = vec3(vec2<f32>(place) + 0.5, 1.0);
    let whole = vec2<f32>(p.size.xy);
    var near = 1.0;
    let slanted = p.op.y == 2u;
    if slanted {
        near = dot(p.f[2].xyz, at);
        if near <= 0.0 || near * p.f[3].y >= 1.0 { return; }
    }
    let to = vec2(dot(p.f[0].xyz, at), dot(p.f[1].xyz, at)) / near;
    var s: vec4<f32>;
    if slanted {
        // How far apart two neighbours on the canvas are in the picture.
        let own = to - whole / 2.0;
        let right = (vec2(p.f[0].x, p.f[1].x) - to * p.f[2].x) / near;
        let down = (vec2(p.f[0].y, p.f[1].y) - to * p.f[2].y) / near;
        let reach = abs(right) + abs(down);
        if any(to < -reach) || any(to > whole + reach) { return; }
        let across = clamp(ceil(length(right) * 0.8), 1.0, 6.0);
        let along = clamp(ceil(length(down) * 0.8), 1.0, 6.0);
        for (var i = 0.0; i < across; i += 1.0) {
            for (var j = 0.0; j < along; j += 1.0) {
                s += alone(to + right * ((i + 0.5) / across - 0.5) + down * ((j + 0.5) / along - 0.5));
            }
        }
        s = floor(s / (across * along) + 0.5);
    } else {
        if any(to < vec2(0.0)) || any(to >= whole) { return; }
        if p.op.y == 0u {
            let i = vec2<i32>(to);
            s = pixel(i.x, i.y);
        } else {
            s = mixed(to);
        }
    }
    s *= p.f[3].x / 255.0;
    let i = place.y * p.size.z + place.x;
    let d = colours(dst[i]) / 255.0;
    var v = s + d * (1.0 - s.w);
    switch p.op.x {
        case 1u: { v = vec4(s.xyz * (1.0 - d.w) + d.xyz * (1.0 - s.w) + s.xyz * d.xyz, v.w); }
        case 2u: { v = s + d - s * d; }
        case 3u: {
            let dark = 2.0 * s.xyz * d.xyz;
            let light = s.w * d.w - 2.0 * (d.w - d.xyz) * (s.w - s.xyz);
            let both = select(light, dark, 2.0 * d.xyz <= vec3(d.w));
            v = vec4(s.xyz * (1.0 - d.w) + d.xyz * (1.0 - s.w) + both, v.w);
        }
        case 4u: { v = min(s + d, vec4(1.0)); }
        case 0u: {}
        default: {
            let both = clamp(together(p.op.x, s, d), vec3(0.0), vec3(1.0));
            v = vec4(min(s.xyz * (1.0 - d.w) + d.xyz * (1.0 - s.w) + both, vec3(1.0)), v.w);
        }
    }
    dst[i] = steps(v * 255.0);
}
