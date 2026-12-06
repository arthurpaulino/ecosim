shader_type spatial;
render_mode diffuse_toon, specular_toon, cull_disabled;

uniform vec4 albedo_color : source_color = vec4(0.32, 0.54, 0.28, 1.0);
uniform vec4 shadow_tint : source_color = vec4(0.14, 0.22, 0.34, 1.0);
uniform vec4 rim_color : source_color = vec4(0.95, 0.90, 0.72, 1.0);
uniform float rim_strength : hint_range(0.0, 1.0) = 0.25;
uniform float grain_scale = 2.4;
uniform float grain_strength : hint_range(0.0, 0.3) = 0.11;
// 0 = ground, 1 = building, 2 = wood/bark, 3 = foliage, 4 = flower
uniform int surface_kind = 0;

varying vec3 world_pos;
varying vec3 world_normal;

float hash3(vec3 p) {
	p = fract(p * 0.3183099 + vec3(0.1, 0.2, 0.3));
	p *= 17.0;
	return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}

float value_noise(vec3 p) {
	vec3 i = floor(p);
	vec3 f = fract(p);
	f = f * f * (3.0 - 2.0 * f);
	float n000 = hash3(i + vec3(0, 0, 0));
	float n100 = hash3(i + vec3(1, 0, 0));
	float n010 = hash3(i + vec3(0, 1, 0));
	float n110 = hash3(i + vec3(1, 1, 0));
	float n001 = hash3(i + vec3(0, 0, 1));
	float n101 = hash3(i + vec3(1, 0, 1));
	float n011 = hash3(i + vec3(0, 1, 1));
	float n111 = hash3(i + vec3(1, 1, 1));
	float nx00 = mix(n000, n100, f.x);
	float nx10 = mix(n010, n110, f.x);
	float nx01 = mix(n001, n101, f.x);
	float nx11 = mix(n011, n111, f.x);
	return mix(mix(nx00, nx10, f.y), mix(nx01, nx11, f.y), f.z);
}

void vertex() {
	world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	world_normal = normalize((MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz);
}

void fragment() {
	vec3 base = albedo_color.rgb;
	float rough = 0.88;
	if (surface_kind == 0) {
		// Organic courtyard meadow & warm earth brushwork, with a warm flagstone apron by the wings.
		float macro = value_noise(world_pos * 0.22);
		float med = value_noise(world_pos * 1.15);
		float fine = value_noise(world_pos * 3.8);
		vec3 lush = vec3(0.36, 0.54, 0.27);
		vec3 warm_earth = vec3(0.49, 0.44, 0.29);
		base = mix(warm_earth, lush, smoothstep(0.24, 0.76, macro * 0.65 + med * 0.35));
		base *= 0.88 + fine * 0.24;
		float apron = step(world_pos.x, 1.9) + step(world_pos.z, -28.1);
		if (apron > 0.5) {
			vec2 tile = fract(world_pos.xz * 0.9);
			float seam = smoothstep(0.03, 0.07, min(min(tile.x, 1.0 - tile.x), min(tile.y, 1.0 - tile.y)));
			vec3 stone = vec3(0.75, 0.70, 0.60) * (0.92 + med * 0.16);
			base = mix(stone * 0.72, stone, seam);
		}
		rough = 0.94;
	} else if (surface_kind == 1) {
		// Sunlit ochre/cream painted stucco with two clean storeys of windows and terracotta roof.
		float plaster = value_noise(world_pos * 0.75) * 0.6 + value_noise(world_pos * 2.4) * 0.4;
		if (world_normal.y > 0.7) {
			base = vec3(0.56, 0.34, 0.25) * (0.86 + plaster * 0.28);
		} else {
			base = vec3(0.75, 0.66, 0.55) * (0.90 + plaster * 0.18);
			float along = abs(world_normal.x) > 0.5 ? world_pos.z : world_pos.x;
			float bay = fract(along / 3.4);
			float storey = fract((world_pos.y - 0.8) / 3.3);
			if (world_pos.y > 1.2 && world_pos.y < 7.2 && bay > 0.24 && bay < 0.76 && storey > 0.18 && storey < 0.74) {
				vec3 glass = vec3(0.20, 0.30, 0.39);
				float mullion = step(0.47, bay) * step(bay, 0.53);
				base = mix(glass, vec3(0.70, 0.63, 0.54), mullion);
				rough = 0.35;
			}
			// Warm stone plinth near the ground.
			if (world_pos.y < 0.8) {
				base = vec3(0.50, 0.45, 0.39) * (0.9 + plaster * 0.2);
			}
		}
	} else if (surface_kind == 2) {
		// Vertically grained warm bark.
		float grain = value_noise(vec3(world_pos.x * 5.5, world_pos.y * 0.7, world_pos.z * 5.5));
		base = mix(base * 0.70, base * 1.18, grain);
		rough = 0.95;
	} else if (surface_kind == 3) {
		// Sun-dappled foliage with warm sunlit upper crowns and cool deep interiors.
		float dapple = value_noise(world_pos * 2.1) * 0.65 + value_noise(world_pos * 5.4) * 0.35;
		float sun_height = clamp(world_pos.y * 0.14, 0.0, 1.0);
		vec3 deep = base * vec3(0.65, 0.76, 0.78);
		vec3 sunlit = base * vec3(1.24, 1.18, 0.82);
		base = mix(deep, sunlit, clamp(dapple * 0.7 + sun_height * 0.45, 0.0, 1.0));
		rough = 0.78;
	} else {
		float brush = value_noise(world_pos * grain_scale);
		base *= (1.0 - grain_strength + brush * grain_strength * 2.0);
	}
	ALBEDO = base;
	ROUGHNESS = rough;
	METALLIC = 0.0;
}

void light() {
	float ndl = dot(NORMAL, LIGHT);
	float lit = ndl * ATTENUATION;
	// Four gouache-style stepped tonal bands with soft transitions.
	float band = smoothstep(-0.08, 0.04, lit) * 0.35
		+ smoothstep(0.22, 0.34, lit) * 0.38
		+ smoothstep(0.62, 0.74, lit) * 0.27;
	vec3 shaded = mix(ALBEDO * shadow_tint.rgb * 1.45, ALBEDO * LIGHT_COLOR * 1.06, band);
	float fresnel = pow(1.0 - clamp(dot(NORMAL, VIEW), 0.0, 1.0), 3.0);
	vec3 rim = rim_color.rgb * fresnel * rim_strength * smoothstep(0.0, 0.5, lit);
	DIFFUSE_LIGHT += (shaded + rim) * 0.85;
}
