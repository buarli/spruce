use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn compute_palette(
        themes: &[CssFile],
        snippets: &[CssFile],
        selected_theme: &str,
        enabled: &HashSet<String>,
    ) -> Palette {
        let theme_css = themes
            .iter()
            .find(|theme| theme.name == selected_theme)
            .map(|theme| theme.css.as_str())
            .unwrap_or("");
        let active: Vec<(String, String)> = snippets
            .iter()
            .filter(|snippet| enabled.contains(&snippet.name))
            .map(|snippet| (snippet.name.clone(), snippet.css.clone()))
            .collect();
        Palette::from_css(theme_css, &active)
    }

    pub(in crate::ui::app) fn set_toast(&mut self, message: impl Into<String>, error: bool) {
        let message = message.into();
        if error && message.contains("rate limiting") {
            if let Some(toast) = &self.toast {
                if toast.error
                    && toast.message.contains("rate limiting")
                    && Instant::now().duration_since(toast.at) < Duration::from_secs(6)
                {
                    return;
                }
            }
        }
        self.toast = Some(Toast {
            message,
            error,
            at: Instant::now(),
        });
        self.toast_seq = self.toast_seq.wrapping_add(1);
    }

    pub(in crate::ui::app) fn auth_status(&mut self, logged_in: bool) {
        self.auth_logged_in = logged_in;
    }

    pub(in crate::ui::app) fn sync_input_styles(&mut self, cx: &mut Context<Self>) {
        let p = self.palette;
        for input in [&self.client_id_input, &self.search_input, &self.soloist_key_input] {
            input.update(cx, |input, _| {
                input.set_style(p.surface, p.outline, p.text, p.dim, p.accent, p.radius_sm);
            });
        }
    }

    pub(in crate::ui::app) fn apply_theme(&mut self, cx: &mut Context<Self>) {
        self.palette = Self::compute_palette(
            &self.themes,
            &self.snippets,
            &self.selected_theme,
            &self.enabled_snippets,
        );
        self.sync_input_styles(cx);
    }

    pub(in crate::ui::app) fn cache_snapshot(&self) -> CacheData {
        CacheData {
            profile: self.profile.clone(),
            playlists: self.playlists.clone(),
            recently_played: self.recent.clone(),
            playback: self.playback.clone(),
            selected_theme: self.selected_theme.clone(),
            enabled_snippets: {
                let mut names: Vec<String> = self.enabled_snippets.iter().cloned().collect();
                names.sort();
                names
            },
            preferred_device_id: self.preferred_device_id.clone(),
            dismissed_recent: {
                let mut keys: Vec<String> = self.dismissed_recent.iter().cloned().collect();
                keys.sort();
                keys
            },
            recommended_playlists: self.recommended_playlists.clone(),
            favourite_artists: self.favourite_artists.clone(),
            show_recommendations: self.show_recommendations,
            show_favourites: self.show_favourites,
        }
    }

    pub(in crate::ui::app) fn toggle_show_recommendations(&mut self, cx: &mut Context<Self>) {
        self.show_recommendations = !self.show_recommendations;
        if !self.show_recommendations && self.view == View::Recommendations {
            self.view = View::Home;
            self.history = vec![View::Home];
            self.history_index = 0;
        }
        self.save_cache(cx);
        cx.notify();
    }

    pub(in crate::ui::app) fn toggle_show_favourites(&mut self, cx: &mut Context<Self>) {
        self.show_favourites = !self.show_favourites;
        if !self.show_favourites && self.view == View::Artists {
            self.view = View::Home;
            self.history = vec![View::Home];
            self.history_index = 0;
        }
        self.save_cache(cx);
        cx.notify();
    }

    pub(in crate::ui::app) fn save_cache(&self, cx: &mut Context<Self>) {
        let cache = self.cache_snapshot();
        let backend = self.backend.clone();
        tasks::spawn_silent(cx, move || backend.save_cache(&cache));
    }
}
