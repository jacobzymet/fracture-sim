#version 150
uniform mat4 InvViewProj;
uniform vec4 Eye;
uniform vec4 Sun;

in vec2 ndc;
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
    vec4 farWorld = InvViewProj * vec4(ndc, 1.0, 1.0);
    vec3 dir = normalize(farWorld.xyz / farWorld.w - Eye.xyz);
    float up = clamp(dir.y, 0.0, 1.0);

    // Physical-inspired daylight Rayleigh/Mie gradient.
    vec3 horizon = vec3(0.84, 0.89, 0.93);
    vec3 midSky = vec3(0.42, 0.63, 0.87);
    vec3 zenith = vec3(0.18, 0.37, 0.66);
    vec3 sky = mix(horizon, midSky, pow(up, 0.42));
    sky = mix(sky, zenith, pow(up, 1.15));

    // Warm forward-scattered sunlight glow + solar disc.
    float sunDot = max(dot(dir, normalize(Sun.xyz)), 0.0);
    sky += vec3(0.95, 0.84, 0.66) * pow(sunDot, 6.0) * 0.22;
    sky += vec3(1.15, 1.05, 0.88) * pow(sunDot, 160.0) * 0.72;
    sky += vec3(1.4, 1.32, 1.15) * smoothstep(0.9992, 0.99985, sunDot) * 0.9;

    // Subtle high-altitude cirrus streaks faded near the horizon.
    if (dir.y > 0.03) {
        vec2 cloudUV = dir.xz / (dir.y + 0.18) * 1.45;
        float c = noise(cloudUV) * 0.62 + noise(cloudUV * 2.4 + 17.3) * 0.38;
        float veil = smoothstep(0.56, 0.86, c) * smoothstep(0.03, 0.28, dir.y) * 0.26;
        vec3 cloudCol = mix(vec3(0.96, 0.97, 0.98), vec3(1.06, 1.01, 0.92), pow(sunDot, 3.0));
        sky = mix(sky, cloudCol, veil);
    }

    // Gentle below-horizon bounce so distant ground edges blend cleanly.
    if (dir.y < 0.0) {
        sky = mix(horizon, vec3(0.58, 0.58, 0.56), smoothstep(0.0, -0.18, dir.y));
    }

    color = vec4(aces(sky), 1.0);
}
