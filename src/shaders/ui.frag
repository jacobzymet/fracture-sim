#version 150
in vec2 uv;
in vec4 tint;
out vec4 color;
uniform sampler2D Atlas;
void main() {
    color = vec4(tint.rgb, tint.a * texture(Atlas,uv).a);
}
