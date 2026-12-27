// SPDX-License-Identifier: GPL-3.0-only
#version 450

layout(location = 0) in vec2 in_uv;
layout(location = 0) out vec4 out_color;

layout(binding = 0) uniform sampler2D u_tex;

layout(push_constant) uniform PresentParams {
    vec4 tint;
} pc;

void main() {
    vec4 c = texture(u_tex, in_uv);
    out_color = vec4(c.rgb * pc.tint.rgb, c.a * pc.tint.a);
}
