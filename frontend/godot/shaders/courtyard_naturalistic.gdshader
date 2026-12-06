shader_type spatial;
render_mode cull_disabled;

uniform vec4 albedo_color : source_color = vec4(0.26, 0.38, 0.22, 1.0);
uniform vec4 variation_color : source_color = vec4(0.18, 0.28, 0.14, 1.0);
uniform float base_roughness : hint_range(0.05, 1.0) = 0.82;
uniform float noise_scale = 1.8;
uniform float translucency : hint_range(0.0, 0.5) = 0.14;
// 0 = ground, 1 = building, 2 = wood/bark, 3 = foliage, 4 = flower
uniform int surface_kind = 0;

varying vec3 world_pos;
varying vec3 world_normal;

float hash3(vec3 p) {
	p = fract(p * 0.3183099 + vec3(0.11, 0.17, 0.23));
	p *= 17.0;
	return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}

float fbm(vec3 p) {
	float total = 0.0;
	float amp = 0.5;
	for (int i = 0; i < 3; i++) {
		vec3 fl = floor(p);
		vec3 fr = fract(p);
		fr = fr * fr * (3.0 - 2.0 * fr);
		float n = mix(
			mix(mix(hash3(fl), hash3(fl + vec3(1,0,0)), fr.x),
				mix(hash3(fl + vec3(0,1,0)), hash3(fl + vec3(1,1,0)), fr.x), fr.y),
			mix(mix(hash3(fl + vec3(0,0,1)), hash3(fl + vec3(1,0,1)), fr.x),
				mix(hash3(fl + vec3(0,1,1)), hash3(fl + vec3(1,1,1)), fr.x), fr.y),
			fr.z);
		total += n * amp;
		p *= 2.13;
		amp *= 0.5;
	}
	return total;
}

void vertex() {
	world_pos = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	world_normal = normalize((MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz);
}

void fragment() {
	float n = fbm(world_pos * noise_scale);
	vec3 col = mix(variation_color.rgb, albedo_color.rgb, clamp(n * 1.15, 0.0, 1.0));
	float rough = clamp(base_roughness + (n - 0.5) * 0.18, 0.08, 0.98);
	float trans = translucency;
	if (surface_kind == 0) {
		// Realistic soil-to-turf courtyard floor with stone walk along the two wings.
		float patch_n = fbm(world_pos * 0.28);
		float turf_n = fbm(world_pos * 2.6);
		vec3 soil = vec3(0.32, 0.25, 0.18);
		vec3 turf = vec3(0.25, 0.37, 0.19);
		vec3 moss = vec3(0.32, 0.42, 0.22);
		col = mix(soil, mix(turf, moss, turf_n), smoothstep(0.22, 0.68, patch_n));
		// Blend gently with soil-water albedo tint from the engine.
		col = mix(col, col * (0.75 + albedo_color.rgb * 0.55), 0.35);
		float apron = step(world_pos.x, 1.9) + step(world_pos.z, -28.1);
		if (apron > 0.5) {
			vec2 tile = fract(world_pos.xz * 0.95);
			float joint = smoothstep(0.025, 0.06, min(min(tile.x, 1.0 - tile.x), min(tile.y, 1.0 - tile.y)));
			vec3 paver = vec3(0.58, 0.56, 0.51) * (0.88 + turf_n * 0.24);
			col = mix(paver * 0.65, paver, joint);
			rough = 0.86;
		} else {
			rough = 0.95;
		}
		trans = 0.0;
	} else if (surface_kind == 1) {
		// Naturalistic limestone/stucco facade with recessed architectural glazing & gravel roof.
		float stucco = fbm(world_pos * 1.3);
		if (world_normal.y > 0.7) {
			col = vec3(0.42, 0.39, 0.36) * (0.84 + stucco * 0.30);
			rough = 0.94;
		} else {
			col = vec3(0.75, 0.72, 0.66) * (0.88 + stucco * 0.22);
			float along = abs(world_normal.x) > 0.5 ? world_pos.z : world_pos.x;
			float bay = fract(along / 3.4);
			float storey = fract((world_pos.y - 0.8) / 3.3);
			if (world_pos.y > 1.2 && world_pos.y < 7.2 && bay > 0.24 && bay < 0.76 && storey > 0.18 && storey < 0.74) {
				vec3 glazing = vec3(0.14, 0.19, 0.23) * (0.85 + stucco * 0.3);
				float frame = step(0.47, bay) * step(bay, 0.53);
				col = mix(glazing, vec3(0.32, 0.31, 0.30), frame);
				rough = 0.18;
			} else if (world_pos.y < 0.8) {
				col = vec3(0.46, 0.44, 0.41) * (0.88 + stucco * 0.24);
				rough = 0.92;
			}
		}
		trans = 0.0;
	} else if (surface_kind == 2) {
		float bark = fbm(vec3(world_pos.x * 6.0, world_pos.y * 0.9, world_pos.z * 6.0));
		col = mix(albedo_color.rgb * 0.58, albedo_color.rgb * 1.12, bark);
		rough = 0.94;
		trans = 0.0;
	} else if (surface_kind == 3) {
		float canopy = fbm(world_pos * 2.8);
		float height_lit = clamp(world_pos.y * 0.13, 0.0, 1.0);
		vec3 shade = albedo_color.rgb * vec3(0.58, 0.68, 0.60);
		vec3 sunleaf = albedo_color.rgb * vec3(1.16, 1.14, 0.85);
		col = mix(shade, sunleaf, clamp(canopy * 0.72 + height_lit * 0.38, 0.0, 1.0));
		rough = 0.72;
		trans = 0.24;
	}
	ALBEDO = col;
	ROUGHNESS = rough;
	METALLIC = 0.0;
	BACKLIGHT = col * trans;
}
