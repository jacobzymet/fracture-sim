#version 150
uniform sampler2D SunDepth;
uniform vec4 Eye;
uniform vec4 Lot;
uniform vec4 Sun;

in vec3 world;
in vec3 normal;
in vec2 uv;
in vec4 sunClip;
flat in float kind;
flat in float shade;
out vec4 color;

float hash(vec2 p) {
    vec3 p3 = fract(p.xyx * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

float materialNoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}

vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

float daylight(float cosine) {
    vec3 q = sunClip.xyz * 0.5 + 0.5;
    if (any(lessThan(q.xy, vec2(0.002))) || any(greaterThan(q.xy, vec2(0.998)))) {
        return 1.0;
    }
    float bias = 0.00010 + (1.0 - cosine) * 0.00048;
    vec2 texel = vec2(1.0 / 2048.0);
    vec2 base = (floor(q.xy / texel - 0.5) + 0.5) * texel;
    vec2 f = (q.xy - base) / texel;
    // Combine overlapping bilinear footprints: the same soft 3x3 filter
    // as nine manual four-tap samples, with just 16 distinct depth fetches.
    vec4 wx = vec4(1.0 - f.x, 1.0, 1.0, f.x);
    vec4 wy = vec4(1.0 - f.y, 1.0, 1.0, f.y);
    float light = 0.0;
    for (int y = 0; y < 4; ++y) {
        for (int x = 0; x < 4; ++x) {
            vec2 p = base + vec2(x - 1, y - 1) * texel;
            light += wx[x] * wy[y] * step(q.z - bias, texture(SunDepth, p).r);
        }
    }
    float edge = max(abs(q.x - 0.5), abs(q.y - 0.5));
    return mix(light / 9.0, 1.0, smoothstep(0.43, 0.49, edge));
}

float stripe(float d, float width, float pixel) {
    return 1.0 - smoothstep(width - pixel * 0.48, width + pixel * 0.52, abs(d));
}

void main() {
    vec3 n = normalize(normal);
    vec3 view = normalize(Eye.xyz - world);
    vec3 sunDir = normalize(Sun.xyz);
    vec3 halfVec = normalize(sunDir + view);
    float cosine = max(dot(n, sunDir), 0.0);
    float ndotv = max(dot(n, view), 0.0);
    float fresnel = pow(1.0 - ndotv, 4.0);
    float sun = daylight(cosine);
    float distanceToEye = length(Eye.xyz - world);
    float grain = hash(gl_FragCoord.xy) - 0.5;

    vec3 albedo;
    float ao = 1.0;
    vec3 spec = vec3(0.0);
    float weather;

    if (kind < 0.5) {
        // Textured concrete test-ground slab with expansion joints and safety perimeter.
        vec2 p = world.xz;
        vec2 pixel = max(fwidth(p), vec2(0.001));
        vec2 joint = abs(fract((p + 6.0) / 12.0) - 0.5) * 12.0;
        vec2 seamWeight = min(vec2(1.0), 0.36 / pixel);
        float seam = max(stripe(joint.x, 0.032, pixel.x) * seamWeight.x,
                         stripe(joint.y, 0.032, pixel.y) * seamWeight.y);
        weather = materialNoise(p * 0.23) * 0.055
                + materialNoise(p * 0.055) * 0.075
                + materialNoise(p * 1.15) * 0.025;
        albedo = vec3(0.60, 0.59, 0.55) * (0.94 + weather - 0.24 * seam);
        float edge = max(abs(p.x) - Lot.x, abs(p.y) - Lot.y);
        ao = mix(0.64, 1.0, smoothstep(-3.5, 5.5, edge));
        float paint = stripe(edge - 7.5, 0.14, max(pixel.x, pixel.y));
        float marks = step(0.76, fract((abs(p.x) + abs(p.y)) * 0.125));
        paint = max(paint, marks * stripe(edge - 8.2, 0.11, max(pixel.x, pixel.y)));
        albedo = mix(albedo, vec3(0.90, 0.71, 0.36), paint * (0.58 + weather * 0.6));
        spec = vec3(0.035) * fresnel * sun;
        albedo += 0.028 * grain;
    } else if (kind > 6.5) {
        // Glazed tabletop tile faces with crisp bevel highlight.
        vec2 edge = min(uv, 1.0 - uv) / max(fwidth(uv), vec2(0.00001));
        float lip = 1.0 - smoothstep(0.0, 1.25, min(edge.x, edge.y));
        albedo = kind < 7.5 ? vec3(0.92, 0.86, 0.76) :
                (kind < 8.5 ? vec3(0.19, 0.32, 0.39) : vec3(0.97, 0.53, 0.19));
        albedo *= 0.96 + 0.06 * materialNoise(uv * 45.0);
        ao = 0.76 + 0.24 * smoothstep(0.0, 0.75, world.y);
        float glint = pow(max(dot(n, halfVec), 0.0), 42.0) * sun;
        spec = vec3(0.24 * glint + lip * 0.10 + 0.08 * fresnel);
    } else if (kind > 5.5) {
        // Warm burst sparks / amber flecks.
        albedo = mix(vec3(0.54, 0.48, 0.40), vec3(1.25, 0.70, 0.20), shade);
        spec = vec3(0.45, 0.26, 0.08) * shade * shade;
    } else if (kind < 3.5 || kind > 4.5) {
        // Architectural concrete, structural trim, detached rubble and smoked glass cladding.
        vec2 coord = world.xy * abs(n.z) + world.xz * abs(n.y) + world.zy * abs(n.x);
        float micro = materialNoise(coord * 1.85) - 0.5;
        float streak = materialNoise(vec2(coord.x * 0.42, coord.y * 0.06)) - 0.5;
        weather = materialNoise(coord * 0.55) * 0.065
                + materialNoise(coord * 0.11) * 0.085
                + micro * 0.045
                + streak * 0.035;
        vec2 px = max(fwidth(uv), vec2(0.0001));
        vec2 cellUV = fract(uv);
        vec2 border = min(cellUV, 1.0 - cellUV);
        vec2 strength = clamp((0.022 + 0.48 * px - border) / px, 0.0, 1.0);
        strength *= min(vec2(1.0), 0.11 / px);
        float joint = max(strength.x, strength.y);
        vec2 lip = clamp((0.055 + 0.48 * px - border) / px, 0.0, 1.0);
        float bevel = (max(lip.x, lip.y) - joint) * min(1.0, 0.08 / max(px.x, px.y));
        vec3 cell = floor((world + vec3(Lot.x, 0.0, Lot.y) - n * 0.01) * Lot.w);
        float tone = kind < 2.5 ? hash(cell.xz + cell.y * vec2(45.0, 83.0)) : hash(floor(uv));

        albedo = vec3(0.75, 0.73, 0.68) * (shade + 0.10 * (tone - 0.5) + weather - 0.075);
        if (kind > 1.5 && kind < 2.5) {
            // Darker structural concrete bands & trim.
            albedo *= vec3(0.76, 0.78, 0.80);
        } else if (kind > 2.5 && kind < 3.5) {
            // Freshly fractured concrete rubble: dusty raw aggregate look.
            albedo = mix(albedo, vec3(0.72, 0.69, 0.63), 0.14) * (1.0 + micro * 0.08);
        }

        if (kind > 4.5) {
            // Architectural smoked curtain-wall glass with mullions & sky reflection.
            vec3 reflected = reflect(-view, n);
            float skyRefl = smoothstep(-0.25, 0.45, reflected.y);
            vec2 pane = fract(vec2((world.x + world.z) * 0.35, world.y * 0.125));
            float mullion = max(
                1.0 - smoothstep(0.02, 0.055, min(pane.x, 1.0 - pane.x)),
                1.0 - smoothstep(0.03, 0.075, min(pane.y, 1.0 - pane.y))
            ) * smoothstep(380.0, 90.0, distanceToEye);
            float floorTone = hash(vec2(floor(world.y * 0.125), floor((world.x + world.z) * 0.35)));
            vec3 glassBase = mix(vec3(0.16, 0.22, 0.27), vec3(0.50, 0.65, 0.79), skyRefl)
                           * (0.86 + 0.22 * floorTone + 0.05 * tone);
            albedo = mix(glassBase, vec3(0.14, 0.16, 0.18), mullion * 0.72);
            float glassGlint = pow(max(dot(n, halfVec), 0.0), 72.0) * sun * (1.0 - mullion * 0.8);
            spec = vec3(0.95, 0.97, 1.0) * (0.48 * glassGlint + 0.24 * fresnel * (0.4 + 0.6 * skyRefl));
        } else {
            spec = vec3(0.045) * fresnel * sun + vec3(0.04) * pow(max(dot(n, halfVec), 0.0), 18.0) * sun;
        }

        albedo *= 1.0 - 0.39 * joint + 0.075 * bevel;
        ao = 0.76 + 0.24 * smoothstep(0.0, 2.8, world.y);
        albedo += 0.026 * grain;
    } else {
        // Forged cast-iron cannonball with pitted roughness & metallic glint.
        vec3 refl = reflect(-view, n);
        float pit = materialNoise(world.xy * 1.4 + world.zy * 1.4);
        float envSky = smoothstep(-0.18, 0.85, refl.y);
        albedo = mix(vec3(0.12, 0.125, 0.135), vec3(0.42, 0.47, 0.53), envSky) * (0.9 + 0.18 * pit);
        if (shade > 1.5) {
            float seam = smoothstep(0.62, 0.88, pit);
            albedo = albedo * vec3(1.38, 0.84, 0.48) + vec3(0.28, 0.09, 0.015) * (0.6 + seam);
        }
        float metalGlint = pow(max(dot(n, halfVec), 0.0), 56.0) * sun;
        spec = vec3(0.95, 0.92, 0.86) * (0.85 * metalGlint)
             + vec3(0.45, 0.56, 0.68) * (0.22 * fresnel);
    }

    // 3-component outdoor lighting: warm sun, cool sky hemisphere, warm ground bounce.
    vec3 skyFill = mix(vec3(0.28, 0.27, 0.25), vec3(0.58, 0.70, 0.86), n.y * 0.5 + 0.5);
    skyFill *= 0.76 + 0.24 * sun;
    vec3 groundBounce = vec3(0.26, 0.24, 0.20) * max(-n.y, 0.0)
                      * (0.40 + 0.60 * smoothstep(32.0, 0.0, world.y));
    vec3 direct = vec3(1.16, 1.05, 0.88) * cosine * sun;
    vec3 lit = albedo * ((skyFill + groundBounce) * ao + direct) + spec;

    // Sunlit atmospheric perspective matching the sky dome horizon.
    float fog = smoothstep(Lot.z * 1.08, Lot.z * 3.1, distanceToEye);
    fog = max(fog, smoothstep(1350.0, 1840.0, distanceToEye));
    vec3 viewDir = normalize(world - Eye.xyz);
    float sunAlign = pow(max(dot(viewDir, sunDir), 0.0), 4.0);
    vec3 fogCol = mix(vec3(0.84, 0.89, 0.93), vec3(0.95, 0.91, 0.84), sunAlign * 0.42);
    color = vec4(aces(mix(lit, fogCol, fog)), 1.0);
}
