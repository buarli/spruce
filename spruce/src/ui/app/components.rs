use std::time::Duration;

use gpui::{
    div, ease_in_out, img, linear_color_stop, linear_gradient, prelude::*, px, rgba, AnyElement,
    Animation, AnimationExt as _, Div, ElementId, FontWeight, IntoElement, ObjectFit, Pixels, Rgba,
    Stateful,
};

use crate::backend::{pick_image, Device, Image, LocalStatus, Track};
use crate::ui::icons::{self, Icon};
use crate::ui::theme::Palette;

pub(in crate::ui::app) fn section_title(p: Palette, title: &str) -> AnyElement {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .child(title.to_string())
        .into_any_element()
}

pub(in crate::ui::app) fn section_header(p: Palette, title: &str, subtitle: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(p.dim)
                .child(subtitle.to_string()),
        )
        .into_any_element()
}

pub(in crate::ui::app) fn empty_panel(
    p: Palette,
    icon: Icon,
    title: &str,
    detail: &str,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .p(px(18.))
        .rounded(px(p.radius))
        .bg(p.panel)
        .border_1()
        .border_color(p.outline)
        .child(
            div()
                .size(px(42.))
                .rounded_full()
                .bg(p.surface)
                .border_1()
                .border_color(p.outline)
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icon, 19.0, p.accent)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.secondary)
                        .child(detail.to_string()),
                ),
        )
        .into_any_element()
}

pub(in crate::ui::app) fn loading_block(p: Palette, label: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .py(px(90.))
        .text_color(p.secondary)
        .text_size(px(13.))
        .child(
            div()
                .size(px(10.))
                .rounded_full()
                .bg(p.accent)
                .with_animation(
                    "loading-pulse",
                    Animation::new(Duration::from_millis(700))
                        .repeat()
                        .with_max_fps(30.0)
                        .with_easing(ease_in_out),
                    |el, delta| el.opacity(0.3 + 0.7 * delta),
                ),
        )
        .child(label.to_string())
        .into_any_element()
}

/// Square icon-only toolbar button used for back/forward, drawer close, etc.
pub(in crate::ui::app) fn icon_button(
    p: Palette,
    id: impl Into<ElementId>,
    size_px: f32,
    bg: Rgba,
    border: bool,
    hover: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(size_px))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(p.radius_sm))
        .bg(bg)
        .when(border, |el| el.border_1().border_color(p.outline))
        .when(hover, |el| el.hover(|style| style.bg(p.surface_hover)))
        .cursor_pointer()
}

/// Standard topbar button with icon + label.
pub(in crate::ui::app) fn toolbar_button(p: Palette, id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(7.))
        .rounded(px(p.radius_sm))
        .bg(p.panel)
        .border_1()
        .border_color(p.outline)
        .hover(|style| style.bg(p.surface_hover))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(p.secondary)
}

/// Compact secondary button used inside the Settings drawer.
pub(in crate::ui::app) fn soft_button(
    p: Palette,
    id: impl Into<ElementId>,
    padding_x: f32,
    padding_y: f32,
    text_size: f32,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(padding_x))
        .py(px(padding_y))
        .rounded(px(p.radius_sm))
        .bg(p.surface)
        .border_1()
        .border_color(p.outline)
        .hover(|style| style.bg(p.surface_hover))
        .cursor_pointer()
        .text_size(px(text_size))
        .text_color(p.secondary)
}

pub(in crate::ui::app) fn volume_from_fraction(fraction: f32) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u32
}

pub(in crate::ui::app) fn fraction_from_x(left: Pixels, width: Pixels, x: Pixels) -> f32 {
    if width.as_f32() <= 0.0 {
        0.0
    } else {
        ((x - left) / width).clamp(0.0, 1.0)
    }
}

pub(in crate::ui::app) fn time_greeting() -> &'static str {
    // SAFETY: `localtime_r` only writes into the provided `tm` buffer and we
    // check the returned pointer before reading it.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return "Good evening";
        }
        match tm.tm_hour {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            _ => "Good evening",
        }
    }
}

pub(in crate::ui::app) fn cover_image(url: Option<&str>, seed: &str, size_px: f32, p: Palette) -> AnyElement {
    let url = url.map(str::trim).filter(|url| !url.is_empty());
    let Some(url) = url else {
        return cover(seed, size_px, p).into_any_element();
    };
    let fallback_seed = seed.to_string();
    let loading_seed = seed.to_string();
    div()
        .size(px(size_px))
        .flex_none()
        .rounded(px(p.radius_sm))
        .overflow_hidden()
        .child(
            img(url.to_string())
                .size(px(size_px))
                .rounded(px(p.radius_sm))
                .object_fit(ObjectFit::Cover)
                .with_loading(move || cover(&loading_seed, size_px, p).into_any_element())
                .with_fallback(move || cover(&fallback_seed, size_px, p).into_any_element()),
        )
        .into_any_element()
}

pub(in crate::ui::app) fn cover_images(
    images: &[Image],
    preferred: usize,
    seed: &str,
    size_px: f32,
    p: Palette,
) -> AnyElement {
    let url = pick_image(images, preferred);
    cover_image(url.as_deref(), seed, size_px, p)
}

pub(in crate::ui::app) fn menu_dots(p: Palette) -> gpui::Svg {
    icons::icon(Icon::MoreHorizontal, 16.0, p.secondary)
}

pub(in crate::ui::app) fn equalizer(p: Palette) -> Div {
    div()
        .flex()
        .items_end()
        .gap(px(2.))
        .h(px(12.))
        .child(div().w(px(2.5)).h(px(7.)).rounded(px(1.)).bg(p.accent))
        .child(div().w(px(2.5)).h(px(11.)).rounded(px(1.)).bg(p.accent))
        .child(div().w(px(2.5)).h(px(8.)).rounded(px(1.)).bg(p.accent))
}

pub(in crate::ui::app) fn track_cover(track: &Track, size_px: f32, p: Palette) -> AnyElement {
    let url = track
        .album
        .as_ref()
        .and_then(|album| pick_image(&album.images, 1));
    cover_image(url.as_deref(), &track.name, size_px, p)
}

pub(in crate::ui::app) fn cover_images_fill(
    images: &[Image],
    preferred: usize,
    seed: &str,
    p: Palette,
) -> AnyElement {
    let url = pick_image(images, preferred);
    let Some(url) = url.map(|url| url.trim().to_string()).filter(|url| !url.is_empty()) else {
        return cover_fill(seed, p).into_any_element();
    };
    let fallback_seed = seed.to_string();
    let loading_seed = seed.to_string();
    div()
        .size_full()
        .child(
            img(url)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_loading(move || cover_fill(&loading_seed, p).into_any_element())
                .with_fallback(move || cover_fill(&fallback_seed, p).into_any_element()),
        )
        .into_any_element()
}

fn cover_art(seed: &str, p: Palette) -> (Rgba, Rgba, String) {
    let hash = seed_hash(seed);
    let r = ((hash >> 16) & 0xff) as f32 / 255.0;
    let g = ((hash >> 8) & 0xff) as f32 / 255.0;
    let b = (hash & 0xff) as f32 / 255.0;
    let raw = Rgba {
        r: 0.25 + r * 0.45,
        g: 0.25 + g * 0.45,
        b: 0.25 + b * 0.45,
        a: 1.0,
    };
    let start = mix(raw, p.accent, 0.25);
    let end = mix(raw, p.bg, 0.45);
    let initial = seed
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('S')
        .to_uppercase()
        .to_string();
    (start, end, initial)
}

pub(in crate::ui::app) fn cover_fill(seed: &str, p: Palette) -> Div {
    let (start, end, initial) = cover_art(seed, p);
    div()
        .size_full()
        .rounded(px(p.radius_sm))
        .bg(linear_gradient(
            135.,
            linear_color_stop(start, 0.0),
            linear_color_stop(end, 1.0),
        ))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(42.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffffffff))
                .child(initial),
        )
}

pub(in crate::ui::app) fn cover(seed: &str, size_px: f32, p: Palette) -> Div {
    let (start, end, initial) = cover_art(seed, p);
    div()
        .size(px(size_px))
        .flex_none()
        .rounded(px(p.radius_sm))
        .bg(linear_gradient(
            135.,
            linear_color_stop(start, 0.0),
            linear_color_stop(end, 1.0),
        ))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(size_px * 0.34))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffffffff))
                .child(initial),
        )
}

pub(in crate::ui::app) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r * (1.0 - t) + b.r * t,
        g: a.g * (1.0 - t) + b.g * t,
        b: a.b * (1.0 - t) + b.b * t,
        a: a.a * (1.0 - t) + b.a * t,
    }
}

pub(in crate::ui::app) fn seed_hash(text: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for byte in text.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

pub(in crate::ui::app) fn format_duration(ms: u64) -> String {
    let total_seconds = ms / 1000;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{minutes}:{seconds:02}")
}

pub(in crate::ui::app) fn devices_empty(devices: &[Device], local: &LocalStatus) -> bool {
    devices.is_empty() && !(local.running || local.starting || local.pairing)
}
