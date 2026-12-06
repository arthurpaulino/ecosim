shader_type spatial;
render_mode cull_disabled;

uniform vec4 albedo_color : source_color = vec4(0.86, 0.87, 0.85, 1.0);
uniform vec4 ink_color : source_color = vec4(0.18, 0.21, 0.24, 1.0);
uniform float edge_strength : hint_range(0.0, 1.0) = 0.55;
uniform float grid_spacing : hint_range(0.0, 10.0) = 0.0;
uniform float grid_alpha : hint_range(0.0, 1.0) = 0.0;
// 0 = ground, 1 = building, 2 = wood/bark, 3 = foliage, 4 = flower
uniform int surface_kind = 0;

varying vec3 world_pos;
varying vec3 world_normal;

void vertex() {
	world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	world_normal = normalize((MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz);
}

void fragment() {
	vec3 base = albedo_color.rgb;
	if (surface_kind == 0) {
		// Clean architectural site plan base with subtle soil-cell grid lines.
		base = vec3(0.83, 0.85, 0.81);
		float apron = step(world_pos.x, 1.9) + step(world_pos.z, -28.1);
		if (apron > 0.5) {
			base = vec3(0.76, 0.76, 0.73);
		}
		if (grid_spacing > 0.01 && grid_alpha > 0.001 && world_normal.y > 0.7) {
			vec2 g = abs(fract(world_pos.xz / grid_spacing - 0.5) - 0.5) / max(fwidth(world_pos.xz / grid_spacing), vec2(0.001));
			float line = 1.0 - min(min(g.x, g.y), 1.0);
			base = mix(base, ink_color.rgb, line * grid_alpha);
		}
	} else if (surface_kind == 1) {
		// Crisp architectural massing with fine elevation fenestration lines.
		base = world_normal.y > 0.7 ? vec3(0.75, 0.78, 0.80) : vec3(0.91, 0.90, 0.87);
		if (world_normal.y <= 0.7) {
			float along = abs(world_normal.x) > 0.5 ? world_pos.z : world_pos.x;
			float bay = fract(along / 3.4);
			float storey = fract((world_pos.y - 0.8) / 3.3);
			if (world_pos.y > 1.2 && world_pos.y < 7.2 && bay > 0.25 && bay < 0.75 && storey > 0.18 && storey < 0.74) {
				base = vec3(0.70, 0.77, 0.82);
				if (bay < 0.28 || bay > 0.72 || storey < 0.21 || storey > 0.71 || abs(bay - 0.5) < 0.025) {
					base = mix(base, ink_color.rgb, 0.50);
				}
			}
		}
	}
	// Clean architectural contour darkening at grazing view angles.
	float rim = 1.0 - clamp(dot(normalize(NORMAL), normalize(VIEW)), 0.0, 1.0);
	float ink = smoothstep(0.62, 0.88, rim) * edge_strength;
	ALBEDO = mix(base, ink_color.rgb, ink);
	ROUGHNESS = 0.96;
	METALLIC = 0.0;
}

void light() {
	float ndl = max(dot(NORMAL, LIGHT), 0.0) * ATTENUATION;
	// Crisp two-tone architectural sun/shade legibility without muddy contrast.
	float tone = mix(0.54, 0.96, smoothstep(0.05, 0.25, ndl));
	DIFFUSE_LIGHT += ALBEDO * LIGHT_COLOR * tone * 0.76;
}
