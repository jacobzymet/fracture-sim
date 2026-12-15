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
    return mix(mix(hash(i), hash(i + vec2(1,0)), f.x),
               mix(hash(i + vec2(0,1)), hash(i + vec2(1,1)), f.x), f.y);
}

float daylight(float cosine) {
    vec3 q = sunClip.xyz * 0.5 + 0.5;
    if (any(lessThan(q.xy, vec2(0.002))) || any(greaterThan(q.xy, vec2(0.998)))) {
        return 1.0;
    }
    float bias = 0.00012 + (1.0 - cosine) * 0.00052;
    vec2 texel = vec2(1.0 / 2048.0);
    vec2 base = (floor(q.xy / texel - 0.5) + 0.5) * texel;
    vec2 f = (q.xy - base) / texel;
    // Combine overlapping bilinear footprints: the same soft 3x3 filter
    // as nine manual four-tap samples, with just 16 distinct depth fetches.
    vec4 wx = vec4(1.0 - f.x,1.0,1.0,f.x);
    vec4 wy = vec4(1.0 - f.y,1.0,1.0,f.y);
    float light = 0.0;
    for (int y = 0; y < 4; ++y) {
        for (int x = 0; x < 4; ++x) {
            vec2 p = base + vec2(x-1,y-1) * texel;
            light += wx[x] * wy[y] * step(q.z - bias, texture(SunDepth,p).r);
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
    float cosine = max(dot(n, Sun.xyz), 0.0);
    float sun = daylight(cosine);
    float distanceToEye = length(Eye.xyz - world);
    float grain = hash(gl_FragCoord.xy) - 0.5;
    vec3 albedo;
    float ao = 1.0;
    float shine = 0.0;
    float weather;
    if (kind < 0.5 && Lot.w < 0.0) {
        vec2 p = world.xz;
        float bank = abs(p.x - 78.0 - 0.22*p.y) - 61.0;
        vec2 street = abs(fract(vec2(p.x+2.5,p.y+28.0)/vec2(61.0,56.0))-0.5)*vec2(61.0,56.0);
        float boundary = max(abs(p.x)/635.0, abs(p.y)/415.0);
        float pavement = (1.0-smoothstep(4.1,5.5,min(street.x,street.y)))
                       * (1.0-smoothstep(0.90,1.21,boundary));
        float park = smoothstep(0.38,0.72,materialNoise(p*0.023));
        vec3 surface = mix(vec3(0.45,0.45,0.416),vec3(0.32,0.39,0.315),park);
        vec3 sea = vec3(0.19,0.325,0.364) + 0.042*materialNoise(p*vec2(0.10,0.018));
        albedo = mix(sea,mix(surface,vec3(0.235,0.254,0.260),pavement),smoothstep(-0.5,1.5,bank));
        albedo = mix(albedo,vec3(0.360,0.421,0.367),smoothstep(1.05,2.8,boundary)*0.67);
        shine = (1.0-smoothstep(-0.5,1.5,bank))*0.16;
    } else if (kind < 0.5) {
        vec2 p = world.xz;
        vec2 pixel = max(fwidth(p), vec2(0.001));
        vec2 joint = abs(fract((p + 6.0) / 12.0) - 0.5) * 12.0;
        vec2 seamWeight = min(vec2(1.0),0.34 / pixel);
        float seam = max(stripe(joint.x,0.032,pixel.x)*seamWeight.x,
                         stripe(joint.y,0.032,pixel.y)*seamWeight.y);
        weather = materialNoise(p * 0.21) * 0.05 + materialNoise(p * 0.054) * 0.065;
        albedo = vec3(0.607,0.600,0.562) * (0.965 + weather - 0.21 * seam);
        float edge = max(abs(p.x) - Lot.x, abs(p.y) - Lot.y);
        ao = mix(0.69, 1.0, smoothstep(-3.0, 4.5, edge));
        float paint = stripe(edge - 7.5, 0.135, max(pixel.x, pixel.y));
        float marks = step(0.76, fract((abs(p.x) + abs(p.y)) * 0.125));
        paint = max(paint, marks * stripe(edge - 8.2, 0.11, max(pixel.x, pixel.y)));
        albedo = mix(albedo, vec3(0.88,0.71,0.39), paint * (0.54 + weather));
        albedo += 0.035 * grain;
    } else if (kind >= 10.0) {
        // Use filtered facade stripes, not geometry for every floor.
        // At a distance the glazing smoothly resolves into a solid color.
        float horizontal=abs(n.z)*world.x+abs(n.x)*world.z;
        vec2 face=vec2(horizontal/3.8,world.y/5.1);
        vec2 pixel=clamp(fwidth(face),vec2(0.001),vec2(1.0));
        vec2 line=abs(fract(face)-0.5);
        vec2 windowBand=smoothstep(vec2(0.10)-pixel*0.5,vec2(0.10)+pixel*0.5,line);
        float detail=(1.0-windowBand.y*0.42)*(1.0-windowBand.x*0.21);
        float glazed=(1.0-abs(n.y))*(1.0-max(pixel.x,pixel.y));
        float reflective=0.5+0.5*reflect(-view,n).y;
        vec3 facade=kind<10.5 ? vec3(0.44,0.63,0.69) :
                   kind<11.5 ? vec3(0.48,0.55,0.60) :
                   kind<12.5 ? vec3(0.73,0.66,0.525) :
                   kind<13.5 ? vec3(0.62,0.66,0.66) : vec3(0.39,0.395,0.36);
        albedo=facade*mix(0.91+0.18*reflective,0.90+0.25*detail,glazed);
        ao=0.7+0.3*smoothstep(0.0,100.0,world.y);
        shine=0.10*pow(1.0-abs(dot(n,view)),3.0);
    } else if (kind > 6.5) {
        // Glazed tile faces. Edge highlights travel with the tile rather
        // than swimming through world-space texture as the pieces turn.
        vec2 edge = min(uv, 1.0-uv) / max(fwidth(uv),vec2(0.00001));
        float lip = 1.0-smoothstep(0.0,1.2,min(edge.x,edge.y));
        albedo = kind < 7.5 ? vec3(0.91,0.856,0.757) :
                (kind < 8.5 ? vec3(0.21,0.33,0.39) : vec3(0.96,0.536,0.207));
        albedo *= 0.97 + 0.05 * materialNoise(uv * 45.0);
        ao = 0.77 + 0.23 * smoothstep(0.0,0.7,world.y);
        shine = lip * 0.095 + 0.21 * pow(max(dot(reflect(-view,n),Sun.xyz),0.0),26.0) * sun;
    } else if (kind > 5.5) {
        albedo = mix(vec3(0.54,0.49,0.41),vec3(0.96,0.59,0.19),shade);
        shine = 0.15 * shade * shade;
    } else if (kind < 3.5 || kind > 4.5) {
        vec2 coord = world.xy * abs(n.z) + world.xz * abs(n.y) + world.zy * abs(n.x);
        weather = materialNoise(coord * 0.58) * 0.055 + materialNoise(coord * 0.12) * 0.075;
        vec2 px = max(fwidth(uv), vec2(0.0001));
        vec2 cellUV = fract(uv);
        vec2 border = min(cellUV,1.0 - cellUV);
        vec2 strength = clamp((0.021 + 0.48 * px - border) / px, 0.0, 1.0);
        strength *= min(vec2(1.0), 0.105 / px);
        float joint = max(strength.x, strength.y);
        vec2 lip = clamp((0.052 + 0.48 * px - border) / px, 0.0, 1.0);
        float bevel = (max(lip.x, lip.y) - joint) * min(1.0, 0.075 / max(px.x,px.y));
        vec3 cell = floor((world + vec3(Lot.x,0.0,Lot.y) - n * 0.01) * Lot.w);
        float tone = kind < 2.5 ? hash(cell.xz + cell.y * vec2(45.0,83.0)) : hash(floor(uv));
        albedo = vec3(0.745,0.730,0.686) * (shade + 0.09 * (tone-0.5) + weather - 0.070);
        if (kind > 1.5 && kind < 2.5) albedo *= vec3(0.80,0.81,0.82);
        if (kind > 4.5) {
            // Smoked cladding. Restrained floor-to-floor variation and a
            // broad reflected sky band keep tall facades legible at distance.
            vec3 reflected = reflect(-view,n);
            float sky = smoothstep(-0.68,0.20,reflected.y);
            float floorTone = hash(vec2(floor(world.y / 8.0),floor((world.x+world.z)/9.0)));
            albedo = mix(vec3(0.28,0.34,0.37),vec3(0.56,0.66,0.70),sky)
                   * (0.91 + 0.15 * floorTone + 0.04 * tone);
            shine = 0.10 * pow(1.0 - abs(dot(n,view)),3.0);
        }
        albedo *= 1.0 - 0.37 * joint + 0.065 * bevel;
        ao = 0.80 + 0.20 * smoothstep(0.0, 2.1, world.y);
        albedo += 0.036 * grain;
    } else {
        // Dark cast metal picks up a broad sky reflection along its rim.
        vec3 refl = reflect(-view,n);
        albedo = mix(vec3(0.16,0.16,0.16),vec3(0.48,0.51,0.54),smoothstep(-0.16,0.9,refl.y));
        if (shade > 1.5) albedo = albedo * vec3(1.45,0.91,0.54) + vec3(0.15,0.05,0.01);
        shine = 0.64 * pow(max(dot(refl,Sun.xyz),0.0),34.0) * sun
              + 0.14 * pow(1.0 - max(dot(n,view),0.0),3.0);
    }
    vec3 ambient = mix(vec3(0.305,0.300,0.285),vec3(0.764,0.805,0.854),n.y*0.5+0.5);
    ambient *= 0.78 + 0.22 * sun;
    vec3 lit = albedo * (ambient * ao + vec3(0.645,0.588,0.506) * cosine * sun) + shine;
    float fog = smoothstep(Lot.z * 1.07, Lot.z * 3.1, distanceToEye);
    fog = max(fog,Lot.w<0.0 ? smoothstep(1510.0,3350.0,distanceToEye) : smoothstep(1350.0,1840.0,distanceToEye));
    color = vec4(mix(lit, vec3(0.792,0.827,0.841),fog),1.0);
}
