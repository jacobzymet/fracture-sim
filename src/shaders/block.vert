#version 150
in vec3 Position;
in vec3 Normal;
in vec2 Face;
in vec4 Placement;
in vec4 Size;
in vec4 Rotation;

uniform mat4 ViewProj;
uniform mat4 LightProj;
uniform vec4 Lot;
uniform vec4 Eye;

out vec3 world;
out vec3 normal;
out vec2 uv;
out vec4 sunClip;
flat out float kind;
flat out float shade;

vec3 rotate(vec3 p) {
    vec3 crossed = 2.0 * cross(Rotation.xyz, p);
    return p + Rotation.w * crossed + cross(Rotation.xyz, crossed);
}

void main() {
    world = Placement.xyz + rotate(Position * Size.xyz);
    normal = rotate(Normal);
    // A single merged box can contain many cells. Face coordinates are in
    // block units, including on an arbitrarily rotated detached panel.
    vec2 spans = abs(Normal.x) * Size.yz + abs(Normal.y) * Size.zx + abs(Normal.z) * Size.xy;
    uv = Face * max(vec2(1.0),round(spans * Lot.w));
    kind = Placement.w;
    if (kind > 6.5) uv = Face;
    shade = Size.w;
    gl_Position = ViewProj * vec4(world, 1.0);
    // At launch a stationary sphere can cover the entire viewport before
    // the first live tick. Clip only the near-eye mesh, not its simulation
    // or shadow. Orbiting away still reveals it while the scene is paused.
    if (kind == 4.0 && distance(Eye.xyz, Placement.xyz) < 1.5 * Size.x) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    }
    sunClip = LightProj * vec4(world, 1.0);
}
