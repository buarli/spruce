use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn drawer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let themes = &self.themes;
        let theme_hashes = &self.theme_hashes;
        let snippets = &self.snippets;
        let selected_theme = &self.selected_theme;
        let enabled = &self.enabled_snippets;
        let local = &self.local;

        let theme_cards: Vec<AnyElement> = themes
            .iter()
            .map(|theme| {
                let active = theme.name == *selected_theme;
                let preview = theme_hashes
                    .iter()
                    .find(|(name, _)| name == &theme.name)
                    .map(|(_, palette)| *palette)
                    .unwrap_or(p);
                let name = theme.name.clone();
                div()
                    .id(format!("theme-card-{}", theme.name))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(if active { p.surface } else { p.panel })
                    .border_1()
                    .border_color(if active { p.accent } else { p.outline })
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_theme(name.clone(), cx);
                    }))
                    .child(
                        div()
                            .w_full()
                            .h(px(56.))
                            .rounded(px(preview.radius_sm.min(6.)))
                            .bg(preview.bg)
                            .border_1()
                            .border_color(preview.outline)
                            .flex()
                            .overflow_hidden()
                            .child(
                                div()
                                    .w(px(28.))
                                    .h_full()
                                    .bg(preview.panel)
                                    .border_r_1()
                                    .border_color(preview.outline)
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .pt(px(8.))
                                    .gap(px(5.))
                                    .child(
                                        div()
                                            .size(px(10.))
                                            .rounded_full()
                                            .bg(preview.accent),
                                    )
                                    .child(div().w(px(14.)).h(px(3.)).bg(preview.secondary)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .p(px(8.))
                                    .child(
                                        div()
                                            .w(px(54.))
                                            .h(px(7.))
                                            .rounded(px(2.))
                                            .bg(preview.text.opacity(0.85)),
                                    )
                                    .child(
                                        div()
                                            .w(px(38.))
                                            .h(px(4.))
                                            .rounded(px(2.))
                                            .bg(preview.dim),
                                    )
                                    .child(
                                        div()
                                            .w(px(60.))
                                            .h(px(12.))
                                            .rounded(px(3.))
                                            .bg(preview.accent),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(12.))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_ellipsis()
                                    .child(theme.name.clone()),
                            )
                            .when(active, |el| {
                                el.child(icons::icon(Icon::Check, 14.0, p.accent))
                            }),
                    )
                    .into_any_element()
            })
            .collect();

        let snippet_rows: Vec<AnyElement> = if snippets.is_empty() {
            vec![div()
                .text_size(px(12.))
                .text_color(p.dim)
                .child("No snippets found in ~/.config/spruce/snippets.")
                .into_any_element()]
        } else {
            snippets
                .iter()
                .map(|snippet| {
                    let on = enabled.contains(&snippet.name);
                    let name = snippet.name.clone();
                    div()
                        .id(format!("snippet-{}", snippet.name))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(9.))
                        .rounded(px(p.radius_sm))
                        .bg(p.surface)
                        .hover(|style| style.bg(p.surface_hover))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_snippet(name.clone(), cx);
                        }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.text)
                                .child(snippet.name.clone()),
                        )
                        .child(
                            div()
                                .w(px(34.))
                                .h(px(18.))
                                .p(px(2.))
                                .rounded_full()
                                .bg(if on { p.accent } else { p.surface_active })
                                .flex()
                                .items_center()
                                .when(on, |el| el.justify_end())
                                .child(
                                    div()
                                        .size(px(14.))
                                        .rounded_full()
                                        .bg(if on { p.on_accent } else { p.secondary }),
                                ),
                        )
                        .into_any_element()
                })
                .collect()
        };

        let local_color = if local.running {
            p.accent
        } else if local.pairing {
            p.warning
        } else if local.error.is_some() {
            p.danger
        } else {
            p.dim
        };
        let local_message = if local.running {
            "Ready. The Spruce device is available in Spotify Connect and used for playback."
        } else if local.pairing {
            "Pair once: in the Spotify app open Connect → Devices → Spruce, then return here."
        } else if local.starting {
            "Starting the embedded Soloist player…"
        } else if let Some(error) = &local.error {
            error.as_str()
        } else {
            "Local playback is idle. Sign in to start Soloist."
        };

        let soloist_hint = "Paste a spak_ key to authenticate the embedded Soloist player. \
                             The key is stored with 0600 permissions in ~/.config/spruce/soloist-key.";

        let account = self
            .profile
            .as_ref()
            .map(|profile| (profile.name().to_string(), profile.email.clone()))
            .unwrap_or_else(|| ("Spotify".to_string(), String::new()));

        let drawer_body = div()
            .flex_1()
            .min_h(px(0.))
            .id("drawer-scroll")
            .overflow_y_scroll()
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("APPEARANCE"),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Themes"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.dim)
                            .child("CSS variables are read from ~/.config/spruce/themes/*.css"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(theme_cards),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        soft_button(p, "open-themes-folder", 10., 7., 11.5)
                            .child("Open themes folder")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_css_folder("themes", cx);
                            })),
                    )
                    .child(
                        soft_button(p, "reload-css", 10., 7., 11.5)
                            .child("Reload CSS")
                            .on_click(cx.listener(|this, _, _, cx| this.reload_css(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Snippets"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.dim)
                            .child("Small CSS add-ons applied on top of the selected theme."),
                    ),
            )
            .child(div().flex().flex_col().gap(px(6.)).children(snippet_rows))
            .child(
                soft_button(p, "open-snippets-folder", 10., 7., 11.5)
                    .self_start()
                    .child("Open snippets folder")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_css_folder("snippets", cx);
                    })),
            )
            .child(div().w_full().h(px(1.)).bg(p.outline))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("CONTENT"),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Home & navigation"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.dim)
                            .child("Choose which discovery sections appear in Spruce."),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(self.toggle_row(
                        "toggle-recommendations",
                        "Show recommendations",
                        "Recommended playlists on Home and in the sidebar.",
                        self.show_recommendations,
                        cx,
                        |this, cx| this.toggle_show_recommendations(cx),
                    ))
                    .child(self.toggle_row(
                        "toggle-favourites",
                        "Show favourite artists",
                        "Favourite artists on Home and in the sidebar.",
                        self.show_favourites,
                        cx,
                        |this, cx| this.toggle_show_favourites(cx),
                    )),
            )
            .child(div().w_full().h(px(1.)).bg(p.outline))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Local playback (Soloist)"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(8.)).rounded_full().bg(local_color))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(p.text)
                                            .child(if local.running {
                                                "Ready on this computer"
                                            } else if local.pairing {
                                                "Waiting for pairing"
                                            } else if local.starting {
                                                "Starting…"
                                            } else {
                                                "Not running"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(p.dim)
                                            .line_height(px(16.))
                                            .child(local_message.to_string()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .line_height(px(16.))
                            .child(soloist_hint),
                    )
                    .child(self.soloist_key_input.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("save-soloist-key")
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(p.radius_sm))
                                    .bg(p.accent)
                                    .hover(|style| style.bg(p.accent_hover))
                                    .cursor_pointer()
                                    .text_color(p.on_accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(12.))
                                    .child("Save key & restart")
                                    .on_click(cx.listener(|this, _, _, cx| this.save_soloist_key(cx))),
                            )
                            .when(!local.running && !local.starting && !local.pairing, |el| {
                                el.child(
                                    soft_button(p, "start-local-player", 12., 8., 12.)
                                        .child("Start player")
                                        .on_click(cx.listener(|this, _, _, cx| this.start_local(cx))),
                                )
                            }),
                    ),
            )
            .child(div().w_full().h(px(1.)).bg(p.outline))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Account"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(account.0),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.dim)
                                    .child(if account.1.is_empty() {
                                        "Spotify account".to_string()
                                    } else {
                                        account.1
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .child(format!(
                                "Redirect URI: {}",
                                crate::backend::core::REDIRECT_URI
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                soft_button(p, "drawer-refresh", 12., 8., 12.)
                                    .child("Refresh library")
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh_home(cx))),
                            )
                            .child(
                                div()
                                    .id("drawer-signout")
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(p.radius_sm))
                                    .bg(p.danger.opacity(0.14))
                                    .border_1()
                                    .border_color(p.danger.opacity(0.4))
                                    .hover(|style| style.bg(p.danger.opacity(0.22)))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(p.danger)
                                    .child("Sign out")
                                    .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
                            ),
                    ),
            );

        let panel = div()
            .id("theme-drawer")
            .absolute()
            .top(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .w(px(420.))
            .bg(p.bg_elevated)
            .border_l_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(60.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(18.))
                    .border_b_1()
                    .border_color(p.outline)
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(
                        icon_button(p, "close-drawer", 30., p.surface, false, true)
                            .child(icons::icon(Icon::Close, 15.0, p.secondary))
                            .on_click(cx.listener(|this, _, _, cx| this.close_drawer(cx))),
                    ),
            )
            .child(drawer_body);

        let os = self.drawer_seq;
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .child(
                div()
                    .id(format!("drawer-backdrop-{}", os))
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(420.))
                    .bottom(px(0.))
                    .bg(rgba(0x00000080))
                    .on_click(cx.listener(|this, _, _, cx| this.close_drawer(cx))),
            )
            .child(
                panel
                    .with_animation(
                        format!("drawer-in-{}", os),
                        Animation::new(Duration::from_millis(240))
                            .with_max_fps(60.0)
                            .with_easing(ease_out_quint()),
                        |el, delta| el.opacity(delta).ml(px((1.0 - delta) * 36.0)),
                    ),
            )
            .into_any_element()
    }
}
