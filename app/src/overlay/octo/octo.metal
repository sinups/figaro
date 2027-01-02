// The octopus: one shape of a head and eight arms, found along the line of sight of each
// pixel. Colours come out multiplied by their opacity.
//
// It is a compute program and not the usual triangles, and it looks only at what `tiles` in
// `paint.rs` names for the place: both keep the memory and the time of the graphics card small.
#include <metal_stdlib>
using namespace metal;

struct Body {
    float4 at;     // pixels of the picture, then where it sits in it
    float4 state;  // pixels in a unit, how high it flies, squash, eyelids
    float4 more;   // mouth, ball, shadow
    float4 look;
    float4 turn[3];
    float4 color, pale, dark;
    float4 arms[8];
    float4 joints[72];
    float4 brim, crown, aside, felt;
    float4 links[13];
    float4 fruit, skin;
    float4 rind[17];
    float4 slice, wedge;
};
struct Sign {
    float4 at;     // place in pixels, size, turn
    float4 color;
    float4 more;   // what it is, age, stroke in pixels
};
// what can be seen in a square of the picture, a bit for each part
struct Tile {
    uint2 arms, shade;
    uint signs[3];
    uint body;     // 1 the head, 2 the shadow of it
    float near, far;
};

constant float CA = 0.8870, SA = 0.4618;
constant float3 F = float3(0, -SA, -CA), EYE = float3(.56, .3, .82);
constant uint HEAD = 64, EYES = 65, FELT = 66, FUR = 67, FRUIT = 68, RIND = 69, SLICE = 70;

static float2 pr(float3 p) { return float2(p.x, p.y * CA - p.z * SA); }
static float smin(float a, float b, float k) { float h = max(k - abs(a - b), 0.) / k; return min(a, b) - h * h * k * .25; }
static float3 local(constant Body& u, float3 p) {
    float3 d = p - float3(0, .55 + u.state.y, 0);
    float3 q = u.turn[0].xyz * d.x + u.turn[1].xyz * d.y + u.turn[2].xyz * d.z;
    float s = u.state.z, w = sqrt(s);
    return float3(q.x * w, (q.y + .5) / s - .5, q.z * w);
}
// how far along a piece of an arm the point is: 0 at the body, 1 at the tip
static float along(constant Body& u, uint n, float3 p) {
    float3 a = u.joints[(n >> 3) + n].xyz, e = u.joints[(n >> 3) + n + 1].xyz - a;
    return (float(n & 7) + clamp(dot(p - a, e) / max(dot(e, e), 1e-5), 0., 1.)) / 8.;
}
static float3 worn(constant Body& u, float3 p) {
    float3 r = p - u.brim.xyz;
    return float3(dot(r, u.aside.xyz), dot(r, u.crown.xyz), dot(r, cross(u.aside.xyz, u.crown.xyz)));
}
static float fluff(float3 p) {
    p += .11 * sin(p.yzx * 6.3 + 1.7);
    float3 q = float3(p.x * .8 + p.z * .6, p.y, p.z * .8 - p.x * .6), r = float3(p.y * .7 + p.x * .7, p.y * .7 - p.x * .7, p.z);
    return (sin(q.x * 12.) * sin(q.y * 13. + 1.) * sin(q.z * 12.) + .5 * sin(r.x * 23.) * sin(r.y * 21.) * sin(r.z * 24. + 2.)) * .03;
}
static float hat(constant Body& u, float3 p, thread uint& who) {
    float3 h = worn(u, p);
    float d = 1e3;
    for (int k = 0; k < 12; k++) {
        float3 a = u.links[k].xyz, e = u.links[k + 1].xyz - a, c = p - a;
        float t = clamp(dot(c, e) / max(dot(e, e), 1e-5), 0., 1.);
        float f = length(c - e * t) - mix(u.links[k].w, u.links[k + 1].w, t);
        if (k < 2) f = max(f, -h.y);
        d = smin(d, f, .07);
    }
    who = FELT;
    float fur = length(float2(length(h.xz) - u.brim.w, h.y * .9)) - u.crown.w;
    if (fur < .1) fur -= fluff(h) * .45;
    fur = min(fur, length(p - u.links[12].xyz) - u.aside.w);
    if (fur < d) { d = fur; who = FUR; }
    return d;
}
static float2 peeled(constant Body& u, float3 q) {
    float a = fract((atan2(q.x, q.z) - u.skin.y) / 6.2832), y = (1. - q.y / max(length(q), 1e-4)) * 1.5;
    return float2((floor(y - a) + 1. + a) / 4. - u.skin.x, a);
}
static float3 sliced(constant Body& u, float3 p) {
    float3 q = p - u.slice.xyz;
    q = float3(q.x, q.y * CA - q.z * SA, q.y * SA + q.z * CA);
    float s = sin(u.wedge.y), c = cos(u.wedge.y);
    return float3(q.x * c + q.y * s, q.y * c - q.x * s, q.z);
}
static float orange(constant Body& u, float3 p, thread uint& who) {
    float3 q = p - u.fruit.xyz;
    float r = u.fruit.w, d = 1e3;
    if (r > .01) {
        float c = cos(atan2(q.x, q.z) * 4.5 - u.skin.y * 4.5);
        float bare = .87 - .045 * pow(1. - abs(c), 3.) * smoothstep(0., .4, length(q.xz));
        d = length(q) - r * mix(bare, 1., smoothstep(-.012, .012, peeled(u, q).x));
        if (u.wedge.x < .999) {
            float m = 3.1416 * (1. - u.wedge.x), a = .75 - m, b = .75 + m;
            float g = q.x * cos(a) - q.z * sin(a), h = q.z * sin(b) - q.x * cos(b);
            d = max(d, (m < 1.5708 ? min(g, h) : max(g, h)) + .02);
        }
        d *= .8;
    }
    who = FRUIT;
    if (u.rind[0].w > .005) for (int k = 0; k < 16; k++) {
        float3 a = u.rind[k].xyz, e = u.rind[k + 1].xyz - a, c = p - a;
        float f = length(c - e * clamp(dot(c, e) / max(dot(e, e), 1e-5), 0., 1.)) - u.rind[k].w;
        if (f < d) { d = f; who = RIND; }
    }
    if (u.slice.w > .01) {
        float R = u.slice.w;
        float3 q = sliced(u, p) - float3(0, R * .4, 0);
        float2 e = float2(max(length(q.xy) - R, q.y), abs(q.z) - R * mix(.16, .42, clamp(-q.y / R, 0., 1.))) + R * .16;
        float f = (length(max(e, 0.)) + min(max(e.x, e.y), 0.) - R * .16) * .85;
        if (f < d) { d = f; who = SLICE; }
    }
    return d;
}
// how far, and what is nearest: a piece of an arm, the head or the eyes
static float shape(constant Body& u, uint2 mask, uint parts, float3 p, thread uint& who) {
    float ball = u.more.y, d = 1e3, ed = 1e3, ad = 1e3;
    who = HEAD;
    if (parts & 1) {
        float3 q = local(u, p), c = q - float3(0, .06, -.02);
        float m = min(u.state.z, 1.) * .92;
        // a cone with round ends
        float2 r = float2(length(c.xz), c.y);
        float k = dot(r, float2(.181818, .983332));
        float cone = k < 0. ? length(r) - .8 : k > 1.081665 ? length(r - float2(0, 1.1)) - 1. : dot(r, float2(.983332, -.181818)) - .8;
        d = mix(cone, length(q - float3(0, .45, 0)) - .96, ball) * m;
        if (ball < .5) ed = (length(float3(abs(q.x), q.yz) - EYE) - .33) * m;
    }
    for (uint w = 0; w < 2; w++) {
        for (uint b = mask[w]; b != 0; b &= b - 1) {
            uint n = ctz(b) + w * 32;
            float3 a = u.joints[(n >> 3) + n].xyz, e = u.joints[(n >> 3) + n + 1].xyz - a;
            a = p - a;
            float h = clamp(dot(a, e) / max(dot(e, e), 1e-5), 0., 1.);
            float f = length(a - e * h) - mix(u.arms[n >> 3].x, u.arms[n >> 3].y, pow((float(n & 7) + h) / 8., .8));
            if (f < ad) {
                ad = f;
                if (f < d) who = n;
            }
        }
    }
    d = smin(d, ad, .26 * (1. - ball * .8));
    if (ed < d) {
        d = ed;
        who = EYES;
    }
    if (parts & 4) {
        uint cloth;
        float f = hat(u, p, cloth);
        if (f < d) { d = f; who = cloth; }
    }
    if (parts & 8) {
        uint food;
        float f = orange(u, p, food);
        if (f < d) { d = f; who = food; }
    }
    return d;
}
static float line(float2 p, float2 a, float2 b) { float2 c = p - a, d = b - a; return length(c - d * clamp(dot(c, d) / max(dot(d, d), 1e-5), 0., 1.)); }
static float box(float2 p, float2 b, float r) { float2 d = abs(p) - b + r; return length(max(d, 0.)) - r; }

static float4 octopus(constant Body& u, constant Tile& tile, float2 at) {
    float unit = u.state.x, lift = u.state.y, lids = u.state.w, mouth = u.more.x, ball = u.more.y;
    float2 s = float2(at.x - u.at.z, u.at.w - at.y) / unit;
    float px = 1. / unit;
    float2 so = s - float2(.42 + lift * .35, -.3 - lift * .75);
    float sh = 1e3;
    for (uint w = 0; w < 2; w++) {
        for (uint b = tile.shade[w]; b != 0; b &= b - 1) {
            uint n = ctz(b) + w * 32, j = (n >> 3) + n;
            sh = min(sh, line(so, pr(u.joints[j].xyz), pr(u.joints[j + 1].xyz)) - mix(u.arms[n >> 3].x, u.arms[n >> 3].y, float(n & 7) / 8.));
        }
    }
    float sb = tile.body & 2 ? (length((so - float2(0, .12)) / float2(1.25, .72)) - 1.) * .8 : 1e3;
    float al = (1. - smoothstep(-.32, .5 + lift * .35, min(sh + .12, sb))) * u.more.z / (1. + lift * .6);
    float4 col = float4(0, 0, 0, al);
    uint head = tile.body & 13;
    if (head == 0 && all(tile.arms == 0)) return col;

    float3 ro = float3(s.x, CA * s.y, -SA * s.y);
    float t = tile.near, best = 1e3, bt = t;
    bool hit = false;
    uint who;
    for (int i = 0; i < 64; i++) {
        float d = shape(u, tile.arms, head, ro + F * t, who);
        if (d < best) { best = d; bt = t; }
        if (d < .004) { hit = true; break; }
        t += d * .9;
        if (t > tile.far) break;
    }
    float cov = hit ? 1. : 1. - smoothstep(0., px * 1.3, best);
    if (cov <= 0.) return col;
    float3 p = ro + F * bt;
    shape(u, tile.arms, head, p, who);
    uint no;
    float2 e = float2(1, -1) * .006;
    float3 n = normalize(e.xyy * shape(u, tile.arms, head, p + e.xyy, no) + e.yyx * shape(u, tile.arms, head, p + e.yyx, no) + e.yxy * shape(u, tile.arms, head, p + e.yxy, no) + e.xxx * shape(u, tile.arms, head, p + e.xxx, no));
    float3 q = local(u, p), v = -F, L = normalize(float3(-.45, .85, .62));
    float3 base = u.color.rgb, pale = u.pale.rgb, dark = u.dark.rgb, c = base;
    float gloss = 1.;
    bool arm = who < HEAD, eye = who == EYES, cloth = who >= FELT;
    if (who >= FRUIT) {
        float3 k = p - u.fruit.xyz;
        float3 skin = float3(1., .52, .08);
        c = skin;
        gloss = 0.;
        if (who == RIND) c = mix(skin, float3(1., .88, .66), smoothstep(.1, .5, n.x * .5 - n.y * .6));
        else if (who == SLICE) {
            float R = u.slice.w;
            float3 q = sliced(u, p) - float3(0, R * .4, 0);
            float r = length(q.xy) / R, a = atan2(q.x, -q.y);
            c = mix(float3(1., .69, .22), float3(1., .58, .1), smoothstep(-.2, 1., sin(a * 11. + 2. * sin(r * 7.)) * smoothstep(.15, .5, r)) * .55);
            c = mix(c, float3(1., .92, .76), max(smoothstep(.84, .95, r), smoothstep(-.13, -.04, q.y / R)));
            gloss = .3;
        } else if (u.wedge.x < .999 && abs(dot(n, normalize(k))) < .55 && length(k) < u.fruit.w * .84) {
            c = mix(float3(1., .64, .16), float3(1., .92, .76), max(smoothstep(.7, .82, length(k) / u.fruit.w), 1. - smoothstep(.03, .09, length(k.xz))));
        } else if (peeled(u, k).x < 0.) {
            float seam = abs(cos(atan2(k.x, k.z) * 4.5 - u.skin.y * 4.5));
            c = mix(float3(1., .9, .72), float3(1., .66, .2), smoothstep(.12, .34, seam));
        }
    } else if (cloth) {
        float3 h = worn(u, p);
        gloss = 0.;
        if (who == FUR) {
            c = float3(.98, .97, .95);
        } else {
            c = u.felt.rgb;
            if (dot(n, u.crown.xyz) < -.8 && h.y < .06) c *= .35;
            float lies = n.y + .07 * sin(p.x * 4.2 + 1.) + .04 * sin(p.x * 9. + p.z * 6.) - mix(1.2, .66, u.look.z);
            c = mix(c, float3(.97, .985, 1.), smoothstep(0., .2, lies) * smoothstep(0., .15, u.look.z));
        }
    } else if (!eye) {
        c = mix(base * 1.03, dark, smoothstep(1.2, -.1, p.y - lift) * .22);
        if (arm) {
            float hz = along(u, who, p);
            float4 A = u.arms[who >> 3];
            float un = dot(n, normalize(float3(p.x, .001, p.z)));
            float tip = smoothstep(.74, .84, hz) * smoothstep(.05, .35, un) * (1. - ball);
            float holds = A.z * smoothstep(.3, .6, hz) * smoothstep(-.75, -.2, n.y + .35);
            float pal = max(tip, holds * .75);
            c = mix(c, pale, pal);
            float k = fract(hz * A.w * 3.2) - .5;
            float cup = 1. - smoothstep(.2, .32, length(float2(k, (A.z > .5 ? n.x - .1 * n.y : un - .75) * 1.3)));
            c = mix(c, mix(pale, float3(1), .75), cup * pal * .8);
            if (ball > .5) c = mix(c, pale, .62);
        } else if (ball < .5 && q.z > 0.) {
            float2 w = float2(abs(q.x), q.y);
            float fr = min(min(length(w - float2(.2, .74)) - .085, length(w - float2(.44, .8)) - .055), length(w - float2(.68, .92)) - .075);
            c = mix(c, dark, (1. - smoothstep(0., .03, fr)) * .55);
            float2 mo = q.xy - float2(0, .1);
            if (mouth < .15) {
                float smile = max(abs(length(mo - float2(0, .12)) - .17) - .018, mo.y);
                c = mix(c, dark * .45, 1. - smoothstep(0., .02, smile));
            } else {
                float op = length(mo / float2(.15 + .09 * max(mouth - 1., 0.), .02 + .13 * mouth)) - 1.;
                c = mix(c, float3(.32, .06, .07), 1. - smoothstep(0., .12, op));
                float to = length((mo + float2(0, .07 * mouth)) / float2(.09, .05 * mouth + .01)) - 1.;
                c = mix(c, float3(.95, .45, .45), (1. - smoothstep(0., .15, to)) * step(op, 0.));
            }
        }
    } else {
        float side = sign(q.x);
        float3 en = normalize(float3(q.x - side * EYE.x, q.y - EYE.y, q.z - EYE.z));
        float3 ax = normalize(float3(u.look.x + side * .04, u.look.y, 1.));
        float3 rx = normalize(cross(float3(0, 1, 0), ax)), ry = cross(ax, rx);
        float2 w = float2(dot(en, rx), dot(en, ry));
        c = float3(.985, .98, .96);
        if (dot(en, ax) > 0.) {
            float r = length(w);
            c = mix(c, float3(.25, .16, .05), 1. - smoothstep(.68, .72, r));
            c = mix(c, mix(float3(1., .83, .3), float3(.88, .6, .13), smoothstep(.2, .6, r)), 1. - smoothstep(.62, .66, r));
            c = mix(c, float3(.06), 1. - smoothstep(0., .04, box(w, float2(.34, .19), .1)));
            c = mix(c, float3(1), 1. - smoothstep(.09, .13, length(w - float2(-.17, .2))));
        }
        float lid = mix(1.15, -.62, lids), li = en.y + .15 * en.x * side;
        if (li > lid) { c = mix(dark * .7, base, smoothstep(0., .1, li - lid)); gloss = .7; } else gloss = 1.2;
    }
    float df = dot(n, L) * .5 + .5, ao = clamp(shape(u, tile.arms, head, p + n * .3, no) / .3, 0., 1.), sky = n.y * .5 + .5;
    if (eye) { ao = mix(ao, 1., .65); df = mix(df, 1., .35); }
    float3 lit = c * (mix(.5, 1.03, df * df) * mix(.72, 1., ao) + .13 * sky);
    if (cloth) {
        lit = c * mix(.8, 1.03, df) * mix(.86, 1., ao) * (1. - .16 * smoothstep(.62, .95, 1. - max(dot(n, v), 0.)));
    } else lit = mix(lit, lit * dark / max(max3(dark.r, dark.g, dark.b), .01), (1. - df) * .4);
    float3 rf = reflect(F, n), lx = normalize(cross(float3(0, 1, 0), L)), ly = cross(L, lx);
    float up = dot(rf, L);
    float pane = up > 0. ? 1. - smoothstep(0., .07, box(float2(dot(rf, lx) + .05, dot(rf, ly)), float2(.17, .14), .05)) : 0.;
    lit += float3(1., .96, .9) * pane * (!arm && !eye ? .5 : .16) * gloss;
    float edge = pow(1. - max(dot(n, v), 0.), 3.);
    if (!cloth) lit += mix(base, float3(1), .45) * edge * max(dot(n, normalize(float3(.9, .25, .25))), 0.) * .45;
    lit += pow(max(up, 0.), 18.) * .07 * gloss;
    return float4(min(lit, 1.) * cov, cov + col.a * (1. - cov));
}

static float4 sign_at(constant Sign& s, float2 at) {
    float2 uv = float2(at.x - s.at.x, s.at.y - at.y) / s.at.z;
    if (max(abs(uv.x), abs(uv.y)) > 1.) return float4(0);
    float c = cos(s.at.w), n = sin(s.at.w);
    float2 p = float2(uv.x * c + uv.y * n, uv.y * c - uv.x * n) * 1.15;
    int kind = int(s.more.x);
    if (kind == 8) {
        float a = atan2(p.y, p.x), r = length(p) / 1.15 * (1. + .05 * sin(a * 2. + s.at.w * 5.) + .03 * sin(a * 5. - s.at.w * 9.));
        float seen = (1. - smoothstep(mix(.45, 0., s.more.z), .92, r)) * s.color.a;
        float3 snow = mix(float3(.83, .905, 1.), float3(.66, .78, .95), smoothstep(0., .9, length(p / 1.15 - float2(-.18, .2))));
        return float4(snow * seen, seen);
    }
    float px = 1.15 / s.at.z, d;
    if (kind == 0) { // heart
        float2 q = float2(abs(p.x), p.y + .62) / 1.05;
        d = q.y + q.x > 1. ? length(q - float2(.25, .75)) - .3536 : min(length(q - float2(0, 1)), length(q - .5 * max(q.x + q.y, 0.))) * sign(q.x - q.y);
    } else if (kind == 1) { // star
        float a = atan2(p.x, p.y), k = 6.2832 / 5.;
        a = abs(fract(a / k + .5) - .5) * k;
        float2 q = length(p) * float2(sin(a), cos(a)), t = float2(0, .85), w = .42 * float2(sin(k / 2.), cos(k / 2.)), g = w - t;
        d = (q.x * g.y - q.y * g.x + t.y * g.x) / -length(g) - .06;
    } else if (kind == 2) { // Z
        d = min(min(line(p, float2(-.5, .55), float2(.5, .55)), line(p, float2(.5, .55), float2(-.5, -.55))), line(p, float2(-.5, -.55), float2(.5, -.55))) - .13;
    } else if (kind == 3) { // dash
        d = line(p, float2(-.7, 0), float2(.7, 0)) - .16;
    } else if (kind == 4) { // ring, it grows
        d = abs(length(p) - mix(.25, .95, 1. - pow(1. - s.more.y, 2.))) - s.more.z * px * .5;
    } else if (kind == 6) { // sheet
        float2 q = abs(p) - float2(.58, .78);
        d = length(max(q, 0.)) + min(max(q.x, q.y), 0.) - .1;
    } else { // dot
        d = length(p) - .8;
    }
    float a = (1. - smoothstep(-px, px, d)) * s.color.a;
    return float4(s.color.rgb * a, a);
}

kernel void draw(uint2 g [[thread_position_in_grid]], constant Body& u [[buffer(0)]], constant Tile* tiles [[buffer(1)]], constant Sign* signs [[buffer(2)]], texture2d<float, access::write> to [[texture(0)]]) {
    if (float(g.x) >= u.at.x || float(g.y) >= u.at.y) return;
    constant Tile& tile = tiles[g.y / 16 * ((uint(u.at.x) + 15) / 16) + g.x / 16];
    float2 at = float2(g) + .5;
    float4 c = float4(0);
    if (any(tile.arms != 0) || any(tile.shade != 0) || tile.body != 0) c = octopus(u, tile, at);
    for (uint w = 0; w < 3; w++) {
        for (uint b = tile.signs[w]; b != 0; b &= b - 1) {
            float4 o = sign_at(signs[ctz(b) + w * 32], at);
            c = signs[ctz(b) + w * 32].more.w > .5 ? c + o * (1. - c.a) : o + c * (1. - o.a);
        }
    }
    to.write(c, g);
}
