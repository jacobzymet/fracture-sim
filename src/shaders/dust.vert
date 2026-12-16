#version 150
in vec2 Corner;
in vec4 Sphere;
in vec4 Meta;

uniform mat4 ViewProj;
uniform vec4 CamRight;
uniform vec4 CamUp;

out vec2 localUV;
out vec3 world;
flat out float age;
flat out float kind;
flat out float seed;

void main() {
    vec3 center = Sphere.xyz;
    float radius = Sphere.w;
    localUV = Corner;
    age = Meta.x;
    kind = Meta.y;
    seed = Meta.z;
    world = center + (CamRight.xyz * Corner.x + CamUp.xyz * Corner.y) * radius;
    gl_Position = ViewProj * vec4(world, 1.0);
}
