#version 150
in vec2 Corner;
out vec2 ndc;

void main() {
    ndc = Corner;
    gl_Position = vec4(Corner, 0.9999, 1.0);
}
