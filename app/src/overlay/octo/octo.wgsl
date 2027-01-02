// The octopus on Windows, the same as `octo.metal`: one shape of a head and eight arms, found
// along the line of sight of each pixel. Colours come out multiplied by their opacity.

struct Body {
    at: vec4f,     // pixels of the picture, then where it sits in it
    state: vec4f,  // pixels in a unit, how high it flies, squash, eyelids
    more: vec4f,   // mouth, ball, shadow
    look: vec4f,
    turn: array<vec4f, 3>,
    color: vec4f,
    pale: vec4f,
    dark: vec4f,
    arms: array<vec4f, 8>,
    joints: array<vec4f, 72>,
    brim: vec4f,
    crown: vec4f,
    aside: vec4f,
    felt: vec4f,
    links: array<vec4f, 13>,
    fruit: vec4f,
    skin: vec4f,
    rind: array<vec4f, 17>,
    slice: vec4f,
    wedge: vec4f,
}
struct Sign {
    at: vec4f,     // place in pixels, size, turn
    color: vec4f,
    more: vec4f,   // what it is, age, stroke in pixels
}

@group(0) @binding(0) var<uniform> u: Body;
@group(0) @binding(1) var<uniform> signs: array<Sign, 80>;

const CA = 0.8870;
const SA = 0.4618;
const F = vec3f(0., -SA, -CA);
const UP = vec3f(0., CA, -SA);
const EYE = vec3f(.56, .3, .82);

// the arms near this pixel, and the middle the body turns round
var<private> mask: u32;
var<private> piv: vec3f;
var<private> parts: u32;

fn pr(p: vec3f) -> vec2f { return vec2f(p.x, p.y * CA - p.z * SA); }
fn smin(a: f32, b: f32, k: f32) -> f32 { let h = max(k - abs(a - b), 0.) / k; return min(a, b) - h * h * k * .25; }
fn cone(p: vec3f, r1: f32, r2: f32, h: f32) -> f32 {
    let b = (r1 - r2) / h;
    let a = sqrt(1. - b * b);
    let q = vec2f(length(p.xz), p.y);
    let k = dot(q, vec2f(-b, a));
    if (k < 0.) { return length(q) - r1; }
    if (k > a * h) { return length(q - vec2f(0., h)) - r2; }
    return dot(q, vec2f(a, b)) - r1;
}
fn local(p: vec3f) -> vec3f {
    let d = p - piv;
    let q = u.turn[0].xyz * d.x + u.turn[1].xyz * d.y + u.turn[2].xyz * d.z;
    let s = u.state.z;
    let w = inverseSqrt(s);
    return vec3f(q.x / w, (q.y + .5) / s - .5, q.z / w);
}
fn body(q: vec3f, ball: f32) -> f32 {
    return mix(cone(q - vec3f(0., .06, -.02), .8, 1., 1.1), length(q - vec3f(0., .45, 0.)) - .96, ball);
}
fn worn(p: vec3f) -> vec3f {
    let r = p - u.brim.xyz;
    return vec3f(dot(r, u.aside.xyz), dot(r, u.crown.xyz), dot(r, cross(u.aside.xyz, u.crown.xyz)));
}
fn fluff(at: vec3f) -> f32 {
    let p = at + .11 * sin(at.yzx * 6.3 + 1.7);
    let q = vec3f(p.x * .8 + p.z * .6, p.y, p.z * .8 - p.x * .6);
    let r = vec3f(p.y * .7 + p.x * .7, p.y * .7 - p.x * .7, p.z);
    return (sin(q.x * 12.) * sin(q.y * 13. + 1.) * sin(q.z * 12.) + .5 * sin(r.x * 23.) * sin(r.y * 21.) * sin(r.z * 24. + 2.)) * .03;
}
fn hat(p: vec3f) -> vec2f {
    let h = worn(p);
    var d = 1e3;
    for (var k = 0u; k < 12u; k++) {
        let a = u.links[k];
        let b = u.links[k + 1u];
        let e = b.xyz - a.xyz;
        let c = p - a.xyz;
        let t = clamp(dot(c, e) / max(dot(e, e), 1e-5), 0., 1.);
        var f = length(c - e * t) - mix(a.w, b.w, t);
        if (k < 2u) { f = max(f, -h.y); }
        d = smin(d, f, .07);
    }
    var fur = length(vec2f(length(h.xz) - u.brim.w, h.y * .9)) - u.crown.w;
    if (fur < .1) { fur -= fluff(h) * .45; }
    fur = min(fur, length(p - u.links[12].xyz) - u.aside.w);
    return select(vec2f(d, 3.), vec2f(fur, 4.), fur < d);
}
fn peeled(q: vec3f) -> f32 {
    let a = fract((atan2(q.x, q.z) - u.skin.y) / 6.2832);
    let y = (1. - q.y / max(length(q), 1e-4)) * 1.5;
    return (floor(y - a) + 1. + a) / 4. - u.skin.x;
}
fn sliced(p: vec3f) -> vec3f {
    let r = p - u.slice.xyz;
    let q = vec3f(r.x, r.y * CA - r.z * SA, r.y * SA + r.z * CA);
    let s = sin(u.wedge.y);
    let c = cos(u.wedge.y);
    return vec3f(q.x * c + q.y * s, q.y * c - q.x * s - u.slice.w * .4, q.z);
}
fn orange(p: vec3f) -> vec2f {
    let q = p - u.fruit.xyz;
    var o = vec2f(1e3, 5.);
    if (u.fruit.w > .01) {
        let c = cos(atan2(q.x, q.z) * 4.5 - u.skin.y * 4.5);
        let bare = .87 - .045 * pow(1. - abs(c), 3.) * smoothstep(0., .4, length(q.xz));
        o.x = length(q) - u.fruit.w * mix(bare, 1., smoothstep(-.012, .012, peeled(q)));
        if (u.wedge.x < .999) {
            let m = 3.1416 * (1. - u.wedge.x);
            let a = .75 - m;
            let b = .75 + m;
            let g = q.x * cos(a) - q.z * sin(a);
            let h = q.z * sin(b) - q.x * cos(b);
            o.x = max(o.x, select(max(g, h), min(g, h), m < 1.5708) + .02);
        }
        o.x *= .8;
    }
    if (u.rind[0].w > .005) {
        for (var k = 0u; k < 16u; k++) {
            let a = u.rind[k].xyz;
            let e = u.rind[k + 1u].xyz - a;
            let c = p - a;
            let f = length(c - e * clamp(dot(c, e) / max(dot(e, e), 1e-5), 0., 1.)) - u.rind[k].w;
            if (f < o.x) { o = vec2f(f, 6.); }
        }
    }
    if (u.slice.w > .01) {
        let R = u.slice.w;
        let l = sliced(p);
        let e = vec2f(max(length(l.xy) - R, l.y), abs(l.z) - R * mix(.16, .42, clamp(-l.y / R, 0., 1.))) + R * .16;
        let f = (length(max(e, vec2f(0.))) + min(max(e.x, e.y), 0.) - R * .16) * .85;
        if (f < o.x) { o = vec2f(f, 7.); }
    }
    return o;
}
// how far, what (0 body, 1 arm, 2 eye, 3 felt, 4 fur, 5 orange, 6 its peel, 7 a slice of it), where along the arm, which arm or side
fn shape(p: vec3f) -> vec4f {
    let q = local(p);
    let ball = u.more.y;
    let m = min(u.state.z, 1.) * .92;
    let d = body(q, ball) * m;
    var ad = 1e3;
    var along = 0.;
    var id = 0.;
    for (var i = 0u; i < 8u; i++) {
        if ((mask & (1u << i)) == 0u) { continue; }
        let A = u.arms[i];
        for (var j = 0u; j < 8u; j++) {
            let a = u.joints[i * 9u + j].xyz;
            let b = u.joints[i * 9u + j + 1u].xyz - a;
            let v = p - a;
            let h = clamp(dot(v, b) / max(dot(b, b), 1e-5), 0., 1.);
            let s = (f32(j) + h) / 8.;
            let e = length(v - b * h) - mix(A.x, A.y, pow(s, .8));
            if (e < ad) { ad = e; along = s; id = f32(i); }
        }
    }
    var o = vec4f(smin(d, ad, .26 * (1. - ball * .8)), select(0., 1., ad < d), along, id);
    let ed = (length(vec3f(abs(q.x), q.yz) - EYE) - .33) * m;
    if (ball < .5 && ed < o.x) { o = vec4f(ed, 2., 0., sign(q.x)); }
    if ((parts & 1u) != 0u) {
        let f = hat(p);
        if (f.x < o.x) { o = vec4f(f, 0., 0.); }
    }
    if ((parts & 2u) != 0u) {
        let f = orange(p);
        if (f.x < o.x) { o = vec4f(f, 0., 0.); }
    }
    return o;
}
fn line(p: vec2f, a: vec2f, b: vec2f) -> f32 { let c = p - a; let d = b - a; return length(c - d * clamp(dot(c, d) / max(dot(d, d), 1e-5), 0., 1.)); }
fn box(p: vec2f, b: vec2f, r: f32) -> f32 { let d = abs(p) - b + r; return length(max(d, vec2f(0.))) - r; }

@vertex fn body_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1., 3., i == 1u), select(-1., 3., i == 2u), 0., 1.);
}

@fragment fn body_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let unit = u.state.x;
    let lift = u.state.y;
    let lids = u.state.w;
    let mouth = u.more.x;
    let ball = u.more.y;
    let s = vec2f(pos.x - u.at.z, u.at.w - pos.y) / unit;
    let px = 1. / unit;
    piv = vec3f(0., .55 + lift, 0.);
    mask = 0u;
    let so = s - vec2f(.42 + lift * .35, -.3 - lift * .75);
    var sh = 1e3;
    for (var i = 0u; i < 8u; i++) {
        var m = 1e3;
        for (var j = 0u; j < 8u; j++) {
            let a = pr(u.joints[i * 9u + j].xyz);
            let b = pr(u.joints[i * 9u + j + 1u].xyz);
            let r = mix(u.arms[i].x, u.arms[i].y, f32(j) / 8.);
            m = min(m, line(s, a, b) - r);
            sh = min(sh, line(so, a, b) - r);
        }
        if (m < .32) { mask |= 1u << i; }
    }
    let sb = (length((so - vec2f(0., .12)) / vec2f(1.25, .72)) - 1.) * .8;
    let al = (1. - smoothstep(-.32, .5 + lift * .35, min(sh + .12, sb))) * u.more.z / (1. + lift * .6);
    let col = vec4f(0., 0., 0., al);
    let mid = vec3f(u.turn[0].y, u.turn[1].y, u.turn[2].y) * .65 + piv;
    parts = 0u;
    if (u.felt.w > 0.) {
        var m = min(length(s - pr(u.brim.xyz)) - u.brim.w - u.crown.w, length(s - pr(u.links[12].xyz)) - u.aside.w);
        for (var k = 0u; k < 13u; k++) { m = min(m, length(s - pr(u.links[k].xyz)) - u.links[k].w); }
        if (m < .2) { parts |= 1u; }
    }
    if (u.skin.z > 0.) {
        var m = min(length(s - pr(u.fruit.xyz)) - u.fruit.w, length(s - pr(u.slice.xyz)) - u.slice.w);
        for (var k = 0u; k < 17u; k++) { m = min(m, length(s - pr(u.rind[k].xyz)) - u.rind[k].w); }
        if (m < .2) { parts |= 2u; }
    }
    if (mask == 0u && parts == 0u && length(s - pr(mid)) > 2.) { return col; }

    let ro = vec3f(s.x, 0., 0.) + UP * s.y;
    var t = -4.5;
    var best = 1e3;
    var bt = 0.;
    var hit = false;
    for (var i = 0; i < 64; i++) {
        let d = shape(ro + F * t).x;
        if (d < best) { best = d; bt = t; }
        if (d < .004) { hit = true; break; }
        t += d * .9;
        if (t > 5.5) { break; }
    }
    let cov = select(1. - smoothstep(0., px * 1.3, best), 1., hit);
    if (cov <= 0.) { return col; }
    if (!hit) { t = bt; }
    let p = ro + F * t;
    let h = shape(p);
    let e = vec2f(1., -1.) * .006;
    let n = normalize(e.xyy * shape(p + e.xyy).x + e.yyx * shape(p + e.yyx).x + e.yxy * shape(p + e.yxy).x + e.xxx * shape(p + e.xxx).x);
    let q = local(p);
    let v = -F;
    let L = normalize(vec3f(-.45, .85, .62));
    let base = u.color.rgb;
    let pale = u.pale.rgb;
    let dark = u.dark.rgb;
    var c = base;
    var gloss = 1.;
    let cloth = h.y > 2.5;
    if (h.y > 4.5) {
        let k = p - u.fruit.xyz;
        c = vec3f(1., .52, .08);
        gloss = 0.;
        if (h.y > 6.5) {
            let R = u.slice.w;
            let l = sliced(p);
            let r = length(l.xy) / R;
            c = mix(vec3f(1., .69, .22), vec3f(1., .58, .1), smoothstep(-.2, 1., sin(atan2(l.x, -l.y) * 11. + 2. * sin(r * 7.)) * smoothstep(.15, .5, r)) * .55);
            c = mix(c, vec3f(1., .92, .76), max(smoothstep(.84, .95, r), smoothstep(-.13, -.04, l.y / R)));
            gloss = .3;
        } else if (h.y > 5.5) {
            c = mix(c, vec3f(1., .88, .66), smoothstep(.1, .5, n.x * .5 - n.y * .6));
        } else if (u.wedge.x < .999 && abs(dot(n, normalize(k))) < .55 && length(k) < u.fruit.w * .84) {
            c = mix(vec3f(1., .64, .16), vec3f(1., .92, .76), max(smoothstep(.7, .82, length(k) / u.fruit.w), 1. - smoothstep(.03, .09, length(k.xz))));
        } else if (peeled(k) < 0.) {
            c = mix(vec3f(1., .9, .72), vec3f(1., .66, .2), smoothstep(.12, .34, abs(cos(atan2(k.x, k.z) * 4.5 - u.skin.y * 4.5))));
        }
    } else if (h.y > 3.5) {
        c = vec3f(.98, .97, .95);
        gloss = 0.;
    } else if (cloth) {
        c = u.felt.rgb;
        gloss = 0.;
        if (dot(n, u.crown.xyz) < -.8 && worn(p).y < .06) { c *= .35; }
        let lies = n.y + .07 * sin(p.x * 4.2 + 1.) + .04 * sin(p.x * 9. + p.z * 6.) - mix(1.2, .66, u.look.z);
        c = mix(c, vec3f(.97, .985, 1.), smoothstep(0., .2, lies) * smoothstep(0., .15, u.look.z));
    } else if (h.y < 1.5) {
        c = mix(base * 1.03, dark, (1. - smoothstep(-.1, 1.2, p.y - lift)) * .22);
        if (h.y > .5) {
            let A = u.arms[u32(h.w)];
            let un = dot(n, normalize(vec3f(p.x, .001, p.z)));
            let tip = smoothstep(.74, .84, h.z) * smoothstep(.05, .35, un) * (1. - ball);
            let holds = A.z * smoothstep(.3, .6, h.z) * smoothstep(-.75, -.2, n.y + .35);
            let pal = max(tip, holds * .75);
            c = mix(c, pale, pal);
            let k = fract(h.z * A.w * 3.2) - .5;
            let cup = 1. - smoothstep(.2, .32, length(vec2f(k, select(un - .75, n.x - .1 * n.y, A.z > .5) * 1.3)));
            c = mix(c, mix(pale, vec3f(1.), .75), cup * pal * .8);
            if (ball > .5) { c = mix(c, pale, .62); }
        } else if (ball < .5 && q.z > 0.) {
            let w = vec2f(abs(q.x), q.y);
            let fr = min(min(length(w - vec2f(.2, .74)) - .085, length(w - vec2f(.44, .8)) - .055), length(w - vec2f(.68, .92)) - .075);
            c = mix(c, dark, (1. - smoothstep(0., .03, fr)) * .55);
            let mo = q.xy - vec2f(0., .1);
            if (mouth < .15) {
                let smile = max(abs(length(mo - vec2f(0., .12)) - .17) - .018, mo.y);
                c = mix(c, dark * .45, 1. - smoothstep(0., .02, smile));
            } else {
                let op = length(mo / vec2f(.15 + .09 * max(mouth - 1., 0.), .02 + .13 * mouth)) - 1.;
                c = mix(c, vec3f(.32, .06, .07), 1. - smoothstep(0., .12, op));
                let to = length((mo + vec2f(0., .07 * mouth)) / vec2f(.09, .05 * mouth + .01)) - 1.;
                c = mix(c, vec3f(.95, .45, .45), (1. - smoothstep(0., .15, to)) * step(op, 0.));
            }
        }
    } else {
        let en = normalize(vec3f(q.x - h.w * EYE.x, q.y - EYE.y, q.z - EYE.z));
        let ax = normalize(vec3f(u.look.x + h.w * .04, u.look.y, 1.));
        let rx = normalize(cross(vec3f(0., 1., 0.), ax));
        let ry = cross(ax, rx);
        let w = vec2f(dot(en, rx), dot(en, ry));
        c = vec3f(.985, .98, .96);
        if (dot(en, ax) > 0.) {
            let r = length(w);
            c = mix(c, vec3f(.25, .16, .05), 1. - smoothstep(.68, .72, r));
            c = mix(c, mix(vec3f(1., .83, .3), vec3f(.88, .6, .13), smoothstep(.2, .6, r)), 1. - smoothstep(.62, .66, r));
            c = mix(c, vec3f(.06), 1. - smoothstep(0., .04, box(w, vec2f(.34, .19), .1)));
            c = mix(c, vec3f(1.), 1. - smoothstep(.09, .13, length(w - vec2f(-.17, .2))));
        }
        let lid = mix(1.15, -.62, lids);
        let li = en.y + .15 * en.x * h.w;
        if (li > lid) { c = mix(dark * .7, base, smoothstep(0., .1, li - lid)); gloss = .7; } else { gloss = 1.2; }
    }
    var df = dot(n, L) * .5 + .5;
    var ao = clamp(shape(p + n * .3).x / .3, 0., 1.);
    let sky = n.y * .5 + .5;
    if (h.y > 1.5 && !cloth) { ao = mix(ao, 1., .65); df = mix(df, 1., .35); }
    var lit = c * (mix(.5, 1.03, df * df) * mix(.72, 1., ao) + .13 * sky);
    if (cloth) {
        lit = c * mix(.8, 1.03, df) * mix(.86, 1., ao) * (1. - .16 * smoothstep(.62, .95, 1. - max(dot(n, v), 0.)));
    } else {
        lit = mix(lit, lit * dark / max(max(dark.r, max(dark.g, dark.b)), .01), (1. - df) * .4);
    }
    let rf = reflect(F, n);
    let lx = normalize(cross(vec3f(0., 1., 0.), L));
    let ly = cross(L, lx);
    let up = dot(rf, L);
    let pane = select(0., 1. - smoothstep(0., .07, box(vec2f(dot(rf, lx) + .05, dot(rf, ly)), vec2f(.17, .14), .05)), up > 0.);
    lit += vec3f(1., .96, .9) * pane * select(.16, .5, h.y < .5) * gloss;
    let edge = select(pow(1. - clamp(dot(n, v), 0., 1.), 3.), 0., cloth);
    lit += mix(base, vec3f(1.), .45) * edge * max(dot(n, normalize(vec3f(.9, .25, .25))), 0.) * .45;
    lit += pow(max(up, 0.), 18.) * .07 * gloss;
    return vec4f(min(lit, vec3f(1.)) * cov, cov + col.a * (1. - cov));
}

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) n: u32,
}

@vertex fn sign_v(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Out {
    let uv = vec2f(f32(i & 1u), f32(i >> 1u)) * 2. - 1.;
    let p = signs[n].at.xy + uv * signs[n].at.z;
    var o: Out;
    o.pos = vec4f(p.x / u.at.x * 2. - 1., 1. - p.y / u.at.y * 2., 0., 1.);
    o.uv = vec2f(uv.x, -uv.y);
    o.n = n;
    return o;
}

@fragment fn sign_f(in: Out) -> @location(0) vec4f {
    let s = signs[in.n];
    let c = cos(s.at.w);
    let n = sin(s.at.w);
    let p = vec2f(in.uv.x * c + in.uv.y * n, in.uv.y * c - in.uv.x * n) * 1.15;
    let kind = i32(s.more.x);
    if (kind == 8) {
        let a = atan2(p.y, p.x);
        let r = length(p) / 1.15 * (1. + .05 * sin(a * 2. + s.at.w * 5.) + .03 * sin(a * 5. - s.at.w * 9.));
        let seen = (1. - smoothstep(mix(.45, 0., s.more.z), .92, r)) * s.color.a;
        let snow = mix(vec3f(.83, .905, 1.), vec3f(.66, .78, .95), smoothstep(0., .9, length(p / 1.15 - vec2f(-.18, .2))));
        return vec4f(snow * seen, seen);
    }
    let px = 1.15 / s.at.z;
    var d: f32;
    if (kind == 0) { // heart
        let q = vec2f(abs(p.x), p.y + .62) / 1.05;
        if (q.y + q.x > 1.) {
            d = length(q - vec2f(.25, .75)) - .3536;
        } else {
            d = min(length(q - vec2f(0., 1.)), length(q - vec2f(.5 * max(q.x + q.y, 0.)))) * sign(q.x - q.y);
        }
    } else if (kind == 1) { // star
        let k = 6.2832 / 5.;
        let a = abs(fract(atan2(p.x, p.y) / k + .5) - .5) * k;
        let q = length(p) * vec2f(sin(a), cos(a));
        let t = vec2f(0., .85);
        let g = .42 * vec2f(sin(k / 2.), cos(k / 2.)) - t;
        d = (q.x * g.y - q.y * g.x + t.y * g.x) / -length(g) - .06;
    } else if (kind == 2) { // Z
        d = min(min(line(p, vec2f(-.5, .55), vec2f(.5, .55)), line(p, vec2f(.5, .55), vec2f(-.5, -.55))), line(p, vec2f(-.5, -.55), vec2f(.5, -.55))) - .13;
    } else if (kind == 3) { // dash
        d = line(p, vec2f(-.7, 0.), vec2f(.7, 0.)) - .16;
    } else if (kind == 4) { // ring, it grows
        d = abs(length(p) - mix(.25, .95, 1. - pow(1. - s.more.y, 2.))) - s.more.z * px * .5;
    } else if (kind == 6) { // sheet
        let q = abs(p) - vec2f(.58, .78);
        d = length(max(q, vec2f(0.))) + min(max(q.x, q.y), 0.) - .1;
    } else { // dot
        d = length(p) - .8;
    }
    let a = (1. - smoothstep(-px, px, d)) * s.color.a;
    return vec4f(s.color.rgb * a, a);
}
