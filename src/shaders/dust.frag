#version 150
uniform vec4 Eye;
uniform vec4 Lot;
uniform vec4 Sun;
uniform vec4 CamRight;
uniform vec4 CamUp;
uniform vec4 CamFwd;

in vec2 localUV;
in vec3 world;
flat in float age;
flat in float kind;
flat in float seed;
out vec4 color;

float hash(vec2 p) {
    vec3 p3 = fract(p.xyx * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}

vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

void main() {
    float r = length(localUV);
    if (r >= 1.0) discard;

    // Slowly swirl procedural billow pattern per puff.
    float ang = seed * 6.28318 + age * (seed > 0.5 ? 0.55 : -0.55);
    float cs = cos(ang);
    float sn = sin(ang);
    vec2 rot = mat2(cs, -sn, sn, cs) * localUV;
    float wisp = noise(rot * 2.4 + vec2(seed * 19.0, age * 0.7)) * 0.65
               + noise(rot * 5.2 + vec2(seed * 41.0, -age * 1.1)) * 0.35;

    float fadeIn = smoothstep(0.0, 0.07, age);
    float fadeOut = pow(max(1.0 - age, 0.0), 1.55);

    if (kind > 3.5) {
        // Brief incandescent flash (muzzle or Burst detonation).
        float core = exp(-r * r * 5.2) * pow(max(1.0 - age, 0.0), 1.9);
        float alpha = clamp(core * (0.85 + 0.25 * wisp), 0.0, 0.92);
        if (alpha < 0.01) discard;
        vec3 col = mix(vec3(1.15, 0.48, 0.12), vec3(1.6, 1.38, 0.95), smoothstep(0.15, 0.75, core));
        color = vec4(aces(col), alpha);
        return;
    }

    float edge = r + (wisp - 0.5) * 0.52;
    float density = smoothstep(0.96, 0.14, edge);
    if (density < 0.01) discard;

    // Approximate 3D sunlit spherical normal across the billowing puff.
    float z = sqrt(max(0.0, 1.0 - r * r));
    vec3 puffNormal = normalize(
        CamRight.xyz * (localUV.x + (wisp - 0.5) * 0.45)
      + CamUp.xyz * (localUV.y + (wisp - 0.5) * 0.45)
      - CamFwd.xyz * z
    );
    float sunWrap = clamp(dot(puffNormal, Sun.xyz) * 0.52 + 0.56, 0.0, 1.0);

    vec3 litCol;
    vec3 darkCol;
    float peakAlpha;
    if (kind > 2.5) {
        // Burst dark blast smoke with a brief warm under-glow.
        litCol = vec3(0.46, 0.43, 0.40);
        darkCol = vec3(0.18, 0.18, 0.19);
        peakAlpha = 0.58;
    } else if (kind > 1.5) {
        // Cannon muzzle smoke.
        litCol = vec3(0.86, 0.87, 0.88);
        darkCol = vec3(0.50, 0.53, 0.57);
        peakAlpha = 0.40;
    } else if (kind > 0.5) {
        // Ground-impact billowing concrete dust cloud.
        litCol = vec3(0.80, 0.76, 0.69);
        darkCol = vec3(0.42, 0.41, 0.39);
        peakAlpha = 0.54;
    } else {
        // Crater masonry dust.
        litCol = vec3(0.77, 0.74, 0.67);
        darkCol = vec3(0.41, 0.40, 0.39);
        peakAlpha = 0.50;
    }

    vec3 col = mix(darkCol, litCol, sunWrap);
    if (kind > 2.5 && age < 0.22) {
        float ember = (1.0 - age / 0.22) * (1.0 - r);
        col += vec3(0.85, 0.35, 0.08) * ember * ember;
    }

    float dist = length(Eye.xyz - world);
    float fog = smoothstep(Lot.z * 1.1, Lot.z * 3.1, dist);
    fog = max(fog, smoothstep(1350.0, 1840.0, dist));
    vec3 viewDir = normalize(world - Eye.xyz);
    float sunAlign = pow(max(dot(viewDir, Sun.xyz), 0.0), 4.0);
    vec3 fogCol = mix(vec3(0.84, 0.89, 0.93), vec3(0.95, 0.91, 0.84), sunAlign * 0.42);
    col = mix(col, fogCol, fog);

    float alpha = density * fadeIn * fadeOut * peakAlpha * (1.0 - fog * 0.7);
    if (alpha < 0.008) discard;
    color = vec4(aces(col), alpha);
}
