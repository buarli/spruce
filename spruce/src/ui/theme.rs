use gpui::{rgb, rgba, Rgba};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Rgba,
    pub bg_elevated: Rgba,
    pub panel: Rgba,
    pub surface: Rgba,
    pub surface_hover: Rgba,
    pub surface_active: Rgba,
    pub outline: Rgba,
    pub text: Rgba,
    pub secondary: Rgba,
    pub dim: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub on_accent: Rgba,
    pub danger: Rgba,
    pub warning: Rgba,
    pub radius: f32,
    pub radius_sm: f32,
    pub compact: bool,
    pub mono: bool,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            bg: rgb(0x0b0d10),
            bg_elevated: rgb(0x12151a),
            panel: rgb(0x15191f),
            surface: rgb(0x1d222a),
            surface_hover: rgb(0x262c36),
            surface_active: rgb(0x303744),
            outline: rgb(0x2a313c),
            text: rgb(0xf4f6f8),
            secondary: rgb(0xaab3bf),
            dim: rgb(0x737d8c),
            accent: rgb(0x1ed760),
            accent_hover: rgb(0x3ce87a),
            on_accent: rgb(0x07130b),
            danger: rgb(0xf5717f),
            warning: rgb(0xf2b85c),
            radius: 10.0,
            radius_sm: 6.0,
            compact: false,
            mono: false,
        }
    }
}

impl Palette {
    pub fn from_css(theme_css: &str, snippets: &[(String, String)]) -> Self {
        let fallback = Self::default();
        let color = |name: &str, default: Rgba| {
            css_var(theme_css, name)
                .and_then(|value| parse_color(&value))
                .unwrap_or(default)
        };
        let mut palette = Self {
            bg: color("bg", fallback.bg),
            bg_elevated: color("bg-elevated", fallback.bg_elevated),
            panel: color("panel", fallback.panel),
            surface: color("surface", fallback.surface),
            surface_hover: color("surface-hover", fallback.surface_hover),
            surface_active: color("surface-active", fallback.surface_active),
            outline: color("outline", fallback.outline),
            text: color("text", fallback.text),
            secondary: color("secondary", fallback.secondary),
            dim: color("dim", fallback.dim),
            accent: color("accent", fallback.accent),
            accent_hover: color("accent-hover", fallback.accent_hover),
            on_accent: color("on-accent", fallback.on_accent),
            danger: color("danger", fallback.danger),
            warning: color("warning", fallback.warning),
            radius: css_var(theme_css, "radius")
                .and_then(|value| parse_px(&value))
                .unwrap_or(fallback.radius),
            radius_sm: css_var(theme_css, "radius-sm")
                .and_then(|value| parse_px(&value))
                .unwrap_or(fallback.radius_sm),
            compact: false,
            mono: css_var(theme_css, "font-ui")
                .map(|value| value.to_lowercase().contains("mono"))
                .unwrap_or(false),
        };
        for (name, css) in snippets {
            if css.contains("border-radius: 0") || css.contains("border-radius:0") {
                palette.radius = 0.0;
                palette.radius_sm = 0.0;
            }
            if name.contains("compact") || css.contains("padding-top: 5px") || css.contains("padding-top:5px") {
                palette.compact = true;
            }
        }
        palette
    }

    pub fn font(&self) -> &'static str {
        if self.mono {
            "JetBrains Mono"
        } else {
            "DejaVu Sans"
        }
    }
}

fn css_var(css: &str, name: &str) -> Option<String> {
    let needle = format!("--{name}:");
    let start = css.find(&needle)? + needle.len();
    let rest = &css[start..];
    let end = rest.find([';', '}']).unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}

fn parse_px(value: &str) -> Option<f32> {
    let trimmed = value.trim();
    trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("rem"))
        .and_then(|number| number.trim().parse::<f32>().ok())
}

pub fn parse_color(value: &str) -> Option<Rgba> {
    let value = value.trim().trim_matches('"').trim_matches('\'');
    if let Some(hex) = value.strip_prefix('#') {
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(Rgba {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                })
            }
            6 => Some(rgb(u32::from_str_radix(hex, 16).ok()?)),
            8 => Some(rgba(u32::from_str_radix(hex, 16).ok()?)),
            _ => None,
        };
    }
    if let Some(inner) = value.strip_prefix("rgba(").or_else(|| value.strip_prefix("rgb(")) {
        let inner = inner.trim_end_matches(')');
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() >= 3 {
            let channel = |text: &str| -> f32 {
                if let Some(percent) = text.strip_suffix('%') {
                    percent.parse::<f32>().unwrap_or(0.0) / 100.0
                } else {
                    text.parse::<f32>().unwrap_or(0.0) / 255.0
                }
            };
            let alpha = parts.get(3).and_then(|text| text.parse::<f32>().ok()).unwrap_or(1.0);
            return Some(Rgba {
                r: channel(parts[0]).clamp(0.0, 1.0),
                g: channel(parts[1]).clamp(0.0, 1.0),
                b: channel(parts[2]).clamp(0.0, 1.0),
                a: alpha.clamp(0.0, 1.0),
            });
        }
    }
    match value.to_lowercase().as_str() {
        "white" => Some(rgb(0xffffff)),
        "black" => Some(rgb(0x000000)),
        "transparent" => Some(rgba(0x00000000)),
        _ => None,
    }
}
