struct WipeUniform {
    kind_progress: vec4<f32>,
    option0: vec4<f32>,
    option1: vec4<f32>,
    option2: vec4<f32>,
    option3: vec4<f32>,
};

@group(0) @binding(0) var under_tex: texture_2d<f32>;
@group(0) @binding(1) var under_smp: sampler;
@group(0) @binding(2) var current_tex: texture_2d<f32>;
@group(0) @binding(3) var current_smp: sampler;
@group(0) @binding(4) var next_tex: texture_2d<f32>;
@group(0) @binding(5) var next_smp: sampler;
@group(0) @binding(6) var mask_tex: texture_2d<f32>;
@group(0) @binding(7) var mask_smp: sampler;
@group(0) @binding(8) var<uniform> wipe: WipeUniform;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0)
    );
    var out: VsOut;
    out.pos = vec4<f32>(positions[index], 0.0, 1.0);
    out.uv = uvs[index];
    return out;
}

fn option(index: i32) -> f32 {
    if (index < 4) { return wipe.option0[index]; }
    if (index < 8) { return wipe.option1[index - 4]; }
    if (index < 12) { return wipe.option2[index - 8]; }
    return wipe.option3[index - 12];
}

fn inside(uv: vec2<f32>) -> bool {
    return all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
}

fn sample_or_zero(tex: texture_2d<f32>, smp: sampler, uv: vec2<f32>) -> vec4<f32> {
    if (!inside(uv)) { return vec4<f32>(0.0); }
    return textureSample(tex, smp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)));
}

fn alpha_over(dst: vec4<f32>, src: vec4<f32>) -> vec4<f32> {
    let out_a = src.a + dst.a * (1.0 - src.a);
    if (out_a <= 0.000001) { return vec4<f32>(0.0); }
    let rgb = (src.rgb * src.a + dst.rgb * dst.a * (1.0 - src.a)) / out_a;
    return vec4<f32>(rgb, out_a);
}

fn mask_fade(mode: i32) -> f32 {
    switch mode {
        case 0: { return 0.0; }
        case 1: { return 0.5; }
        case 2: { return 0.75; }
        case 3: { return 0.875; }
        case 4: { return 0.9375; }
        case 5: { return 0.96875; }
        case 6: { return 0.984375; }
        case 7: { return 0.9921875; }
        default: { return 1.0; }
    }
}

fn mask_reveal(progress: f32, threshold: f32, fade: f32) -> f32 {
    if (fade <= 0.000001) { return select(0.0, 1.0, progress >= threshold); }
    return clamp((progress - threshold * (1.0 - fade)) / fade, 0.0, 1.0);
}

fn luminance(c: vec4<f32>) -> f32 {
    return dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114)) * c.a;
}

fn rect_sample(tex: texture_2d<f32>, smp: sampler, uv: vec2<f32>, rect: vec4<f32>, alpha: f32) -> vec4<f32> {
    let local = (uv - rect.xy) / max(rect.zw, vec2<f32>(0.000001));
    let c = sample_or_zero(tex, smp, local);
    return vec4<f32>(c.rgb, c.a * alpha);
}

fn move_rect(direction: i32, mode: i32, progress: f32, incoming: bool) -> vec4<f32> {
    if (mode == 0) { return vec4<f32>(0.0, 0.0, 1.0, 1.0); }
    if (mode == 1) {
        var start = vec2<f32>(0.0);
        var end = vec2<f32>(0.0);
        if (incoming) {
            if (direction == 0) { start.y = -1.0; }
            else if (direction == 1) { start.y = 1.0; }
            else if (direction == 2) { start.x = -1.0; }
            else { start.x = 1.0; }
        } else {
            if (direction == 0) { end.y = 1.0; }
            else if (direction == 1) { end.y = -1.0; }
            else if (direction == 2) { end.x = 1.0; }
            else { end.x = -1.0; }
        }
        return vec4<f32>(mix(start, end, progress), 1.0, 1.0);
    }
    let scale = max(select(1.0 - progress, progress, incoming), 0.000001);
    var rect = vec4<f32>(0.0, 0.0, 1.0, 1.0);
    if (direction <= 1) {
        rect.w = scale;
        if ((direction == 1) == incoming) { rect.y = 1.0 - scale; }
    } else {
        rect.z = scale;
        if ((direction == 3) == incoming) { rect.x = 1.0 - scale; }
    }
    return rect;
}

fn scale_rect(mode: i32, scale_value: f32) -> vec4<f32> {
    let s = max(scale_value, 0.000001);
    var anchor = vec2<f32>(0.5, 0.5);
    var scale = vec2<f32>(s, s);
    switch mode {
        case 1: { anchor = vec2<f32>(0.0, 0.0); }
        case 2: { anchor = vec2<f32>(1.0, 0.0); }
        case 3: { anchor = vec2<f32>(0.0, 1.0); }
        case 4: { anchor = vec2<f32>(1.0, 1.0); }
        case 5: { scale.x = 1.0; }
        case 6: { scale.y = 1.0; }
        case 7: { anchor = vec2<f32>(0.0, 0.0); scale.x = 1.0; }
        case 8: { anchor = vec2<f32>(0.0, 1.0); scale.x = 1.0; }
        case 9: { anchor = vec2<f32>(0.0, 0.0); scale.y = 1.0; }
        case 10: { anchor = vec2<f32>(1.0, 0.0); scale.y = 1.0; }
        case 11: {
            anchor = clamp(
                vec2<f32>(option(2) / max(wipe.kind_progress.z, 1.0), option(3) / max(wipe.kind_progress.w, 1.0)),
                vec2<f32>(0.0),
                vec2<f32>(1.0),
            );
        }
        default: {}
    }
    return vec4<f32>(anchor * (vec2<f32>(1.0) - scale), scale);
}

fn scale_uv(mode: i32, rate_in: f32) -> vec4<f32> {
    let rate = clamp(rate_in, 0.000001, 1.0);
    let vrate = rate;
    switch mode {
        case 0: { return vec4<f32>(0.5 - 0.5 * rate, 0.5 - 0.5 * vrate, rate, vrate); }
        case 1: { return vec4<f32>(0.0, 0.0, rate, vrate); }
        case 2: { return vec4<f32>(1.0 - rate, 0.0, rate, vrate); }
        case 3: { return vec4<f32>(0.0, 1.0 - vrate, rate, vrate); }
        case 4: { return vec4<f32>(1.0 - rate, 1.0 - vrate, rate, vrate); }
        case 5: {
            let edge = mix(0.49, 1.0, vrate);
            return vec4<f32>(0.0, 1.0 - edge, 1.0, 2.0 * edge - 1.0);
        }
        case 6: {
            let edge = mix(0.49, 1.0, rate);
            return vec4<f32>(1.0 - edge, 0.0, 2.0 * edge - 1.0, 1.0);
        }
        case 7: { return vec4<f32>(0.0, 0.0, 1.0, vrate); }
        case 8: { return vec4<f32>(0.0, 1.0 - vrate, 1.0, vrate); }
        case 9: { return vec4<f32>(0.0, 0.0, rate, 1.0); }
        case 10: { return vec4<f32>(1.0 - rate, 0.0, rate, 1.0); }
        case 11: {
            let x = clamp(option(2) / max(wipe.kind_progress.z, 1.0), 0.0, 1.0);
            let y = clamp(option(3) / max(wipe.kind_progress.w, 1.0), 0.0, 1.0);
            return vec4<f32>(x - x * rate, y - y * vrate, rate, vrate);
        }
        default: { return vec4<f32>(0.0, 0.0, 1.0, 1.0); }
    }
}

fn sample_uv_box(tex: texture_2d<f32>, smp: sampler, uv: vec2<f32>, box: vec4<f32>, alpha: f32) -> vec4<f32> {
    let sample_uv = box.xy + uv * box.zw;
    let c = textureSample(tex, smp, clamp(sample_uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    return vec4<f32>(c.rgb, c.a * alpha);
}

fn sample_mosaic(tex: texture_2d<f32>, smp: sampler, uv: vec2<f32>, cut: f32) -> vec4<f32> {
    // The native point sampler reads the first texel of each square.
    let dims = wipe.kind_progress.zw;
    let cell = cut * dims.x;
    let grid = floor(uv * dims / cell) * cell;
    return textureSample(tex, smp, (floor(grid) + 0.5) / dims);
}

fn explosion(tex: texture_2d<f32>, smp: sampler, uv: vec2<f32>, step: vec2<f32>) -> vec4<f32> {
    let lo = vec2<f32>(0.0);
    let hi = vec2<f32>(1.0);
    return
        textureSample(tex, smp, clamp(uv, lo, hi)) * 0.19 +
        textureSample(tex, smp, clamp(uv + step * 1.0, lo, hi)) * 0.17 +
        textureSample(tex, smp, clamp(uv + step * 2.0, lo, hi)) * 0.15 +
        textureSample(tex, smp, clamp(uv + step * 3.0, lo, hi)) * 0.13 +
        textureSample(tex, smp, clamp(uv + step * 4.0, lo, hi)) * 0.11 +
        textureSample(tex, smp, clamp(uv + step * 5.0, lo, hi)) * 0.09 +
        textureSample(tex, smp, clamp(uv + step * 6.0, lo, hi)) * 0.07 +
        textureSample(tex, smp, clamp(uv + step * 7.0, lo, hi)) * 0.05 +
        textureSample(tex, smp, clamp(uv + step * 8.0, lo, hi)) * 0.03 +
        textureSample(tex, smp, clamp(uv + step * 9.0, lo, hi)) * 0.01;
}

fn explosion_cross(tex: texture_2d<f32>, smp: sampler, uv: vec2<f32>, step: vec2<f32>) -> vec4<f32> {
    let lo = vec2<f32>(0.0);
    let hi = vec2<f32>(1.0);
    return
        textureSample(tex, smp, clamp(uv, lo, hi)) * 0.40 +
        textureSample(tex, smp, clamp(uv + step * 2.0, lo, hi)) * 0.24 +
        textureSample(tex, smp, clamp(uv + step * 4.0, lo, hi)) * 0.16 +
        textureSample(tex, smp, clamp(uv + step * 6.0, lo, hi)) * 0.14 +
        textureSample(tex, smp, clamp(uv + step * 8.0, lo, hi)) * 0.06;
}

fn wipe_shimi_source(color_in: vec4<f32>, fade: f32, progress: f32, reverse: bool) -> vec4<f32> {
    var color = color_in;
    let brightness = dot(vec3<f32>(0.299, 0.587, 0.114), color.rgb);
    let hide = select(brightness > progress, brightness < 1.0 - progress, reverse);
    if (hide) {
        // shader.cfx ps_tex1_shimi / ps_tex1_shimi_inv:
        //   color.a = tex.a * (c0.x - lerp(c0.x, 0.0, c0.w))
        // which simplifies to tex.a * fade * progress.
        color.a = color.a * max(fade * progress, 0.0);
    }
    return color;
}

fn affected_color(uv: vec2<f32>) -> vec4<f32> {
    let kind = i32(round(wipe.kind_progress.x));
    let p = clamp(wipe.kind_progress.y, 0.0, 1.0);
    let current = textureSample(current_tex, current_smp, uv);
    let next = textureSample(next_tex, next_smp, uv);

    // After WIPE starts, FRONT is the newly prepared scene and NEXT is the
    // saved old scene.  C_tnm_wnd::disp_proc_wipe_for_cross_fade draws
    // under+NEXT first, then fades the under+FRONT wipe buffer in from
    // progress 0 to 255.  Types 1 and 2 are the corresponding fixed FRONT and
    // fixed NEXT modes.  These inputs are complete scenes, not isolated
    // transparent target layers.
    if (kind == 0) {
        if (p <= 0.0) { return next; }
        if (p >= 1.0) { return current; }
        return mix(next, current, p);
    }
    if (kind == 1) { return current; }
    if (kind == 2) { return next; }

    if (kind >= 240 && kind <= 243) {
        let step = (wipe.option3.xy - uv) * wipe.option3.z;
        let tr = wipe.option3.w;
        if (kind == 240 || kind == 242) {
            let front = explosion_cross(current_tex, current_smp, uv, step);
            let old = explosion_cross(next_tex, next_smp, uv, step);
            return mix(front, old, tr);
        }
        // The single-texture shader writes the vertex opacity directly.
        if (select(option(5), option(7), kind == 241) == 0.0) {
            let old = explosion(next_tex, next_smp, uv, step);
            return alpha_over(current, vec4<f32>(old.rgb, tr));
        }
        let front = explosion(current_tex, current_smp, uv, step);
        return alpha_over(next, vec4<f32>(front.rgb, tr));
    }

    // Every remaining wipe transitions from NEXT (the saved old scene) at p=0
    // to FRONT (the prepared new scene) at p=1.
    if (p <= 0.0) { return next; }
    if (p >= 1.0) { return current; }

    if (kind == 200) {
        let direction = ((i32(option(0)) % 4) + 4) % 4;
        // Op1 = 次絵 (NEW / current_tex) incoming movement,
        // Op2 = 元絵 (OLD / next_tex) outgoing movement.
        let new_mode = i32(option(1));
        let old_mode = i32(option(2));
        let new_c = rect_sample(current_tex, current_smp, uv, move_rect(direction, new_mode, p, true), 1.0);
        let old_c = rect_sample(next_tex, next_smp, uv, move_rect(direction, old_mode, p, false), 1.0);
        return select(alpha_over(old_c, new_c), alpha_over(new_c, old_c), new_mode == 0);
    }
    if (kind == 210) {
        // 次絵を拡大表示: NEW expands over stationary OLD.
        let rect = scale_rect(i32(option(0)), p);
        let alpha = select(1.0, p, i32(option(1)) == 1);
        let moving = rect_sample(current_tex, current_smp, uv, rect, alpha);
        return alpha_over(next, moving);
    }
    if (kind == 211) {
        // 元絵を縮小表示: OLD shrinks over stationary NEW.
        let rect = scale_rect(i32(option(0)), 1.0 - p);
        let alpha = select(1.0, 1.0 - p, i32(option(1)) == 1);
        let moving = rect_sample(next_tex, next_smp, uv, rect, alpha);
        return alpha_over(current, moving);
    }
    if (kind == 212) {
        // 元絵を拡大後、次絵に変更して縮小表示.
        if (p < 0.5) { return sample_uv_box(next_tex, next_smp, uv, scale_uv(i32(option(0)), mix(1.0, 0.001, p * 2.0)), 1.0); }
        return sample_uv_box(current_tex, current_smp, uv, scale_uv(i32(option(0)), mix(0.001, 1.0, (p - 0.5) * 2.0)), 1.0);
    }
    if (kind == 213) {
        // 次絵を拡大状態からフェードINしながら縮小表示.
        let new_c = sample_uv_box(current_tex, current_smp, uv, scale_uv(i32(option(0)), mix(0.333, 1.0, p)), p);
        return alpha_over(next, new_c);
    }
    if (kind == 214) {
        // 元絵をフェードOUTしながら拡大表示.
        let old_c = sample_uv_box(next_tex, next_smp, uv, scale_uv(i32(option(0)), mix(1.0, 0.333, p)), 1.0 - p);
        return alpha_over(current, old_c);
    }
    if (kind == 215) {
        let sx = clamp(option(2) / max(wipe.kind_progress.z, 1.0), 0.0, 1.0);
        let sy = clamp(option(3) / max(wipe.kind_progress.w, 1.0), 0.0, 1.0);
        let ex = clamp(option(4) / max(wipe.kind_progress.z, 1.0), 0.0, 1.0);
        let ey = clamp(option(5) / max(wipe.kind_progress.w, 1.0), 0.0, 1.0);
        let specified = vec4<f32>(min(sx, ex), min(sy, ey), max(abs(ex - sx), 1.0 / max(wipe.kind_progress.z, 1.0)), max(abs(ey - sy), 1.0 / max(wipe.kind_progress.w, 1.0)));
        let alpha_mode = i32(option(0));
        let alpha = select(select(1.0, 1.0 - p, alpha_mode == 2), p, alpha_mode == 1);
        if (i32(option(1)) == 0) {
            // Op1=0: NEW expands from specified rect to full screen over OLD.
            let rect = mix(specified, vec4<f32>(0.0, 0.0, 1.0, 1.0), p);
            return alpha_over(next, rect_sample(current_tex, current_smp, uv, rect, alpha));
        }
        // Op1=1: OLD shrinks from full screen to specified rect over NEW.
        let rect = mix(vec4<f32>(0.0, 0.0, 1.0, 1.0), specified, p);
        return alpha_over(current, rect_sample(next_tex, next_smp, uv, rect, alpha));
    }
    if (kind == 220 || kind == 221) {
        let vertical = option(0) == 0.0;
        let axis = select(uv.x, uv.y, vertical);
        let count = select(wipe.kind_progress.z, wipe.kind_progress.w, vertical) / max(option(1), 1.0);
        let strip = (trunc(axis * count) - count * 0.1) / count;
        let shift = sin(strip * option(2) * 3.14 + wipe.option3.x) * wipe.option3.y;
        let warped = uv + select(vec2<f32>(0.0, shift), vec2<f32>(shift, 0.0), vertical);
        if (kind == 220) {
            // The two weights fall to zero together at the midpoint.
            let old = sample_or_zero(next_tex, next_smp, warped);
            let front = sample_or_zero(current_tex, current_smp, warped);
            return old * wipe.option3.z + front * wipe.option3.w;
        }
        if (option(4) == 0.0) {
            let front = sample_or_zero(current_tex, current_smp, warped);
            return alpha_over(next, vec4<f32>(front.rgb, front.a * wipe.option3.w));
        }
        let old = sample_or_zero(next_tex, next_smp, warped);
        return alpha_over(current, vec4<f32>(old.rgb, old.a * wipe.option3.w));
    }
    if (kind == 230 || kind == 231) {
        let cut = wipe.option3.x;
        let tr = wipe.option3.z;
        if (wipe.option3.y != 0.0) {
            let old = sample_mosaic(next_tex, next_smp, uv, cut);
            return alpha_over(current, vec4<f32>(old.rgb, tr));
        }
        let front = sample_mosaic(current_tex, current_smp, uv, cut);
        return alpha_over(next, vec4<f32>(front.rgb, tr));
    }
    if (kind == 50) {
        // Original type 50 draws NEXT first and then draws FRONT through
        // tec_tex1_shimi / tec_tex1_shimi_inv. option[0] selects the fade
        // constant and option[1] selects the inverse technique.
        let processed = wipe_shimi_source(
            current,
            mask_fade(i32(option(0))),
            p,
            i32(option(1)) != 0,
        );
        return alpha_over(next, processed);
    }
    if (kind == 901) {
        let shrink = i32(option(0)) != 0;
        let cells = clamp(option(3), 1.0, 64.0);
        let tile = max(floor(wipe.kind_progress.zw / cells), vec2<f32>(1.0));
        let pixel = floor(uv * wipe.kind_progress.zw);
        let row = floor(pixel.y / tile.y);
        let stagger = cells > 1.0 && option(4) != 0.0 && (i32(row) & 1) != 0;
        let local = pixel + vec2<f32>(select(0.0, floor(tile.x * 0.5), stagger), 0.0);
        let d = local - floor(local / tile) * tile - (floor(tile * 0.5) - 1.0);
        let dims = vec2<f32>(textureDimensions(mask_tex));
        let scale = wipe.option3.z;
        let cs = wipe.option3.x;
        let sn = wipe.option3.y;
        let src = vec2<f32>(cs * d.x + sn * d.y, -sn * d.x + cs * d.y) / max(scale, 0.000001);
        let muv = (floor(src + 0.5) + floor(dims * 0.5) - 0.5) / dims;
        var mask_value = 0.0;
        if (scale > 0.0 && inside(muv)) {
            mask_value = luminance(textureSample(mask_tex, mask_smp, muv));
        }
        // White (>= 0.5) marks the mask interior. For Op0=0 (expand), interior
        // grows from 0 to cover the screen and reveals NEW; for Op0=1 (shrink),
        // interior shrinks from full screen to 0 and holds OLD while exterior reveals NEW.
        let in_mask = mask_value >= 0.5;
        let reveal = select(select(0.0, 1.0, in_mask), select(1.0, 0.0, in_mask), shrink);
        return mix(next, current, reveal);
    }
    if (kind == 900 || (kind >= 5 && kind < 200)) {
        let mask_value = luminance(textureSample(mask_tex, mask_smp, uv));
        let reveal = mask_reveal(p, 1.0 - mask_value, mask_fade(i32(option(0))));
        // After C_elm_stage_list::wipe(), FRONT is the prepared/new scene and
        // NEXT is the saved pre-wipe/old scene. C++ disp_proc_wipe_for_mask()
        // draws NEXT first, then draws FRONT into wipe buffer 0 and reveals
        // that buffer through the mask. Therefore reveal=0 must show NEXT and
        // reveal=1 must show FRONT. The previous order was exactly reversed,
        // which is especially obvious for blind masks (102/122/142/152).
        return mix(next, current, reveal);
    }
    return mix(next, current, p);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let kind = i32(round(wipe.kind_progress.x));
    if (kind == 0 || kind == 1 || kind == 2) {
        // The cross fades on their own, ahead of the effect families.
        let p = clamp(wipe.kind_progress.y, 0.0, 1.0);
        let current = textureSample(current_tex, current_smp, uv);
        let next = textureSample(next_tex, next_smp, uv);
        let t = select(select(p, 1.0, kind == 1), 0.0, kind == 2);
        return mix(next, current, t);
    }
    let under = textureSample(under_tex, under_smp, uv);
    return alpha_over(under, affected_color(uv));
}
