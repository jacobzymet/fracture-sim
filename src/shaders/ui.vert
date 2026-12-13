#version 150
in vec2 Position;
in vec2 UV;
in vec4 Tint;
out vec2 uv;
out vec4 tint;
uniform vec2 Extent;
void main() {
    uv = UV;
    tint = Tint;
    gl_Position = vec4((Position / Extent * 2.0 - 1.0) * vec2(1.0,-1.0),0.0,1.0);
}
