//! Monochrome inline-SVG icon set for the GPUI interface.
//!
//! GPUI rasterizes [`gpui::Svg`] elements from raw SVG bytes into an alpha mask
//! and tints that mask with the element's text color. Every icon below is
//! therefore drawn with neutral white paint on a transparent background
//! (`stroke="#fff"` / `fill="#fff"`) and inherits its real color from the
//! palette supplied to [`icon`].
//!
//! All icons use a `24x24` viewBox, a 2px stroke unless they are intentionally
//! solid glyphs (transport controls, the filled heart, dot menus), and rounded
//! caps and joins so they stay crisp from 14px up to 24px and beyond.

use gpui::{px, svg, Rgba, Styled as _, Svg};

const PLAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 5.5v13l10.5-6.5L8 5.5Z" fill="#fff"/></svg>"##;

const PAUSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="6" y="4" width="4" height="16" rx="1" fill="#fff"/><rect x="14" y="4" width="4" height="16" rx="1" fill="#fff"/></svg>"##;

const SKIP_PREVIOUS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 19V5l-9.5 7L19 19Z" fill="#fff"/><rect x="4.5" y="5" width="2.5" height="14" rx="1" fill="#fff"/></svg>"##;

const SKIP_NEXT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 19V5l9.5 7L5 19Z" fill="#fff"/><rect x="17" y="5" width="2.5" height="14" rx="1" fill="#fff"/></svg>"##;

const SHUFFLE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 3 21 3 21 8"/><line x1="4" y1="20" x2="21" y2="3"/><polyline points="21 16 21 21 16 21"/><line x1="15" y1="15" x2="21" y2="21"/><line x1="4" y1="4" x2="9" y2="9"/></svg>"##;

const REPEAT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="17 3 20 6 17 9"/><path d="M3 11V9a4 4 0 0 1 4-4h13"/><polyline points="7 21 4 18 7 15"/><path d="M21 13v2a4 4 0 0 1-4 4H4"/></svg>"##;

const REPEAT_ONE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="17 3 20 6 17 9"/><path d="M3 11V9a4 4 0 0 1 4-4h13"/><polyline points="7 21 4 18 7 15"/><path d="M21 13v2a4 4 0 0 1-4 4H4"/><path d="M11 10.5h1.5V15"/></svg>"##;

const HOME: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5V20a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 20Z"/><path d="M9.5 21.5V15h5v6.5"/></svg>"##;

const SEARCH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><line x1="16.5" y1="16.5" x2="21" y2="21"/></svg>"##;

const LIBRARY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m16 6 4 14"/><path d="M12 6v14"/><path d="M8 8v12"/><path d="M4 4v16"/></svg>"##;

const QUEUE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><circle cx="4" cy="6" r="1" fill="#fff" stroke="none"/><circle cx="4" cy="12" r="1" fill="#fff" stroke="none"/><circle cx="4" cy="18" r="1" fill="#fff" stroke="none"/></svg>"##;

const HEART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/></svg>"##;

const HEART_FILLED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" fill="#fff"/></svg>"##;

const MORE_HORIZONTAL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="5" cy="12" r="1.5" fill="#fff" stroke="none"/><circle cx="12" cy="12" r="1.5" fill="#fff" stroke="none"/><circle cx="19" cy="12" r="1.5" fill="#fff" stroke="none"/></svg>"##;

const MORE_VERTICAL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="5" r="1.5" fill="#fff" stroke="none"/><circle cx="12" cy="12" r="1.5" fill="#fff" stroke="none"/><circle cx="12" cy="19" r="1.5" fill="#fff" stroke="none"/></svg>"##;

const CLOSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="6" x2="18" y2="18"/><line x1="18" y1="6" x2="6" y2="18"/></svg>"##;

const REFRESH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>"##;

const CHEVRON_LEFT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>"##;

const CHEVRON_RIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 18 15 12 9 6"/></svg>"##;

const ARROW_LEFT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="19" y1="12" x2="5" y2="12"/><polyline points="12 19 5 12 12 5"/></svg>"##;

const ARROW_RIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="5" y1="12" x2="19" y2="12"/><polyline points="12 5 19 12 12 19"/></svg>"##;

const PLUS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>"##;

const EXTERNAL_LINK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/><polyline points="15 3 21 3 21 9"/><line x1="10" y1="14" x2="21" y2="3"/></svg>"##;

const LIST_MUSIC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15V6"/><circle cx="18.5" cy="15.5" r="2.5"/><path d="M12 12H3"/><path d="M16 6H3"/><path d="M12 18H3"/></svg>"##;

const VOLUME_HIGH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 3 9 3 15 6 15 11 19 11 5"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M19 5a10 10 0 0 1 0 14"/></svg>"##;

const VOLUME_MUTE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 3 9 3 15 6 15 11 19 11 5"/><line x1="16" y1="9" x2="22" y2="15"/><line x1="22" y1="9" x2="16" y2="15"/></svg>"##;

const MUSIC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>"##;

const DISC: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/></svg>"##;

const CHECK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>"##;

const SPARKLES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l1.7 4.3L18 9l-4.3 1.7L12 15l-1.7-4.3L6 9l4.3-1.7L12 3Z"/><path d="M19 14l.9 2.1L22 17l-2.1.9L19 20l-.9-2.1L16 17l2.1-.9L19 14Z"/><path d="M5 15l.7 1.8L7.5 18l-1.8.7L5 20.5l-.7-1.8L2.5 18l1.8-.7L5 15Z"/></svg>"##;

const STAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 3 14.9 9 21.5 9.8 16.6 14.3 17.9 20.8 12 17.4 6.1 20.8 7.4 14.3 2.5 9.8 9.1 9 12 3"/></svg>"##;

const SETTINGS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="6" x2="20" y2="6"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="18" x2="20" y2="18"/><circle cx="9" cy="6" r="2.5" fill="#fff"/><circle cx="15" cy="12" r="2.5" fill="#fff"/><circle cx="8" cy="18" r="2.5" fill="#fff"/></svg>"##;

/// Every icon shipped by the UI.
///
/// Each variant maps to a static, monochrome SVG document rendered through
/// [`icon`] so it picks up the active palette color.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// Filled right-pointing triangle; play transport control.
    Play,
    /// Two filled vertical bars; pause transport control.
    Pause,
    /// Filled left-pointing triangle with a leading bar; previous track.
    SkipPrevious,
    /// Filled right-pointing triangle with a trailing bar; next track.
    SkipNext,
    /// Crossing arrows; toggle shuffle playback.
    Shuffle,
    /// Looping arrows; toggle repeat playback.
    Repeat,
    /// Looping arrows with a "1"; repeat the current track.
    RepeatOne,
    /// House outline; home navigation.
    Home,
    /// Magnifying glass; search navigation.
    Search,
    /// Upright book spines; library navigation.
    Library,
    /// Bulleted lines; playback queue.
    Queue,
    /// Outlined heart; unfavorited track or album.
    Heart,
    /// Solid heart; favorited track or album.
    HeartFilled,
    /// Horizontal three-dot menu.
    MoreHorizontal,
    /// Vertical three-dot menu.
    MoreVertical,
    /// Diagonal cross; dismiss or close.
    Close,
    /// Circular arrows; refresh data.
    Refresh,
    /// Left-pointing chevron; previous page or collapse.
    ChevronLeft,
    /// Right-pointing chevron; next page or expand.
    ChevronRight,
    /// Left-pointing arrow; back navigation.
    ArrowLeft,
    /// Right-pointing arrow; forward navigation.
    ArrowRight,
    /// Plus sign; add to library or create.
    Plus,
    /// Box with an outward arrow; open in an external app or browser.
    ExternalLink,
    /// Musical note beside list lines; queue or playlist track list.
    ListMusic,
    /// Speaker with sound waves; volume on.
    VolumeHigh,
    /// Speaker with a cross; volume muted.
    VolumeMute,
    /// Beamed musical notes; track or album.
    Music,
    /// Concentric circles; disc or album.
    Disc,
    /// Tick mark; confirmation or selected state.
    Check,
    /// Sparkle cluster; recommended content.
    Sparkles,
    /// Outlined star; favourite artists.
    Star,
    /// Horizontal sliders; settings and customization.
    Settings,
}

impl Icon {
    /// All icon variants, in stable declaration order.
    #[allow(dead_code)]
    pub const ALL: [Icon; 32] = [
        Icon::Play,
        Icon::Pause,
        Icon::SkipPrevious,
        Icon::SkipNext,
        Icon::Shuffle,
        Icon::Repeat,
        Icon::RepeatOne,
        Icon::Home,
        Icon::Search,
        Icon::Library,
        Icon::Queue,
        Icon::Heart,
        Icon::HeartFilled,
        Icon::MoreHorizontal,
        Icon::MoreVertical,
        Icon::Close,
        Icon::Refresh,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::ArrowLeft,
        Icon::ArrowRight,
        Icon::Plus,
        Icon::ExternalLink,
        Icon::ListMusic,
        Icon::VolumeHigh,
        Icon::VolumeMute,
        Icon::Music,
        Icon::Disc,
        Icon::Check,
        Icon::Sparkles,
        Icon::Star,
        Icon::Settings,
    ];

    /// Returns the static SVG document bytes for this icon.
    ///
    /// The document is a self-contained `24x24` SVG drawn with neutral white
    /// paint on a transparent background, suitable for GPUI's alpha-mask SVG
    /// renderer.
    pub fn svg(self) -> &'static [u8] {
        match self {
            Icon::Play => PLAY.as_bytes(),
            Icon::Pause => PAUSE.as_bytes(),
            Icon::SkipPrevious => SKIP_PREVIOUS.as_bytes(),
            Icon::SkipNext => SKIP_NEXT.as_bytes(),
            Icon::Shuffle => SHUFFLE.as_bytes(),
            Icon::Repeat => REPEAT.as_bytes(),
            Icon::RepeatOne => REPEAT_ONE.as_bytes(),
            Icon::Home => HOME.as_bytes(),
            Icon::Search => SEARCH.as_bytes(),
            Icon::Library => LIBRARY.as_bytes(),
            Icon::Queue => QUEUE.as_bytes(),
            Icon::Heart => HEART.as_bytes(),
            Icon::HeartFilled => HEART_FILLED.as_bytes(),
            Icon::MoreHorizontal => MORE_HORIZONTAL.as_bytes(),
            Icon::MoreVertical => MORE_VERTICAL.as_bytes(),
            Icon::Close => CLOSE.as_bytes(),
            Icon::Refresh => REFRESH.as_bytes(),
            Icon::ChevronLeft => CHEVRON_LEFT.as_bytes(),
            Icon::ChevronRight => CHEVRON_RIGHT.as_bytes(),
            Icon::ArrowLeft => ARROW_LEFT.as_bytes(),
            Icon::ArrowRight => ARROW_RIGHT.as_bytes(),
            Icon::Plus => PLUS.as_bytes(),
            Icon::ExternalLink => EXTERNAL_LINK.as_bytes(),
            Icon::ListMusic => LIST_MUSIC.as_bytes(),
            Icon::VolumeHigh => VOLUME_HIGH.as_bytes(),
            Icon::VolumeMute => VOLUME_MUTE.as_bytes(),
            Icon::Music => MUSIC.as_bytes(),
            Icon::Disc => DISC.as_bytes(),
            Icon::Check => CHECK.as_bytes(),
            Icon::Sparkles => SPARKLES.as_bytes(),
            Icon::Star => STAR.as_bytes(),
            Icon::Settings => SETTINGS.as_bytes(),
        }
    }
}

/// Builds a tinted inline-SVG element for `icon`.
///
/// The SVG is rendered as an alpha mask and painted with `color`, so it
/// automatically follows the active palette. `size` is the width and height
/// of the square icon box in pixels.
pub fn icon(icon: Icon, size: f32, color: Rgba) -> Svg {
    svg()
        .data(icon.svg())
        .size(px(size))
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_icon_is_a_valid_standalone_svg() {
        for icon in Icon::ALL {
            let bytes = icon.svg();
            assert!(!bytes.is_empty(), "{icon:?} has no SVG data");
            let text = std::str::from_utf8(bytes)
                .unwrap_or_else(|_| panic!("{icon:?} SVG data is not valid UTF-8"));
            assert!(
                text.starts_with("<svg "),
                "{icon:?} SVG must start with an <svg> root"
            );
            assert!(
                text.ends_with("</svg>"),
                "{icon:?} SVG must end with </svg>"
            );
            assert_eq!(
                text.matches("<svg").count(),
                1,
                "{icon:?} must have exactly one <svg> root"
            );
            assert_eq!(
                text.matches("</svg>").count(),
                1,
                "{icon:?} must close its <svg> root once"
            );
            assert!(
                text.contains(r#"viewBox="0 0 24 24""#),
                "{icon:?} must declare a 24x24 viewBox"
            );
            assert!(
                text.contains(r#"xmlns="http://www.w3.org/2000/svg""#),
                "{icon:?} must declare the SVG namespace"
            );
            assert!(
                !text.contains("currentColor"),
                "{icon:?} must use explicit neutral paint for the alpha mask"
            );
            assert!(
                text.contains("#fff"),
                "{icon:?} must paint its mask in neutral white"
            );
            assert_eq!(
                text.matches('<').count(),
                text.matches('>').count(),
                "{icon:?} has unbalanced angle brackets"
            );
        }
    }

    #[test]
    fn every_icon_has_a_unique_body() {
        let mut seen = HashSet::new();
        for icon in Icon::ALL {
            let text = std::str::from_utf8(icon.svg()).unwrap();
            let body_start = text.find('>').unwrap() + 1;
            let body_end = text.rfind("</svg>").unwrap();
            let body = &text[body_start..body_end];
            assert!(!body.trim().is_empty(), "{icon:?} has an empty body");
            assert!(
                seen.insert(body.to_owned()),
                "{icon:?} duplicates the geometry of another icon"
            );
        }
        assert_eq!(seen.len(), Icon::ALL.len());
    }

    #[test]
    fn all_listing_matches_icon_count() {
        assert_eq!(Icon::ALL.len(), 32);
        let unique: HashSet<Icon> = Icon::ALL.iter().copied().collect();
        assert_eq!(unique.len(), Icon::ALL.len());
    }
}
