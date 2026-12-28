use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn select_theme(&mut self, name: String, cx: &mut Context<Self>) {
        if self.selected_theme == name {
            return;
        }
        self.selected_theme = name;
        self.apply_theme(cx);
        self.save_cache(cx);
        self.set_toast(format!("Theme: {}", self.selected_theme), false);
        cx.notify();
    }

    pub(in crate::ui::app) fn toggle_snippet(&mut self, name: String, cx: &mut Context<Self>) {
        if self.enabled_snippets.contains(&name) {
            self.enabled_snippets.remove(&name);
        } else {
            self.enabled_snippets.insert(name);
        }
        self.apply_theme(cx);
        self.save_cache(cx);
        cx.notify();
    }

    pub(in crate::ui::app) fn reload_css(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || (backend.list_css("themes"), backend.list_css("snippets")),
            |this, result, cx| {
                match result {
                    (Ok(themes), Ok(snippets)) => {
                        this.themes = themes;
                        this.snippets = snippets;
                        if !this.themes.iter().any(|theme| theme.name == this.selected_theme) {
                            this.selected_theme = this
                                .themes
                                .iter()
                                .find(|theme| theme.name == "Default")
                                .or_else(|| this.themes.first())
                                .map(|theme| theme.name.clone())
                                .unwrap_or_else(|| "Default".to_string());
                        }
                        let snippets = &this.snippets;
                        this.enabled_snippets
                            .retain(|name| snippets.iter().any(|snippet| &snippet.name == name));
                        this.theme_hashes = this
                            .themes
                            .iter()
                            .map(|theme| (theme.name.clone(), Palette::from_css(&theme.css, &[])))
                            .collect();
                        this.apply_theme(cx);
                        this.set_toast("Reloaded CSS files from disk.", false);
                    }
                    (Err(error), _) | (_, Err(error)) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn open_css_folder(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.open_css_folder(kind),
            |this, result, cx| {
                if let Err(error) = result {
                    this.set_toast(error, true);
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn save_soloist_key(&mut self, cx: &mut Context<Self>) {
        let key = self.soloist_key_input.read(cx).content().trim().to_string();
        if key.is_empty() {
            self.set_toast("Paste your Spotify Soloist key first.", true);
            cx.notify();
            return;
        }
        self.soloist_key_input.update(cx, |input, cx| input.clear(cx));
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.set_soloist_key(&key),
            |this, result, cx| {
                match result {
                    Ok(()) => {
                        this.set_toast("Soloist key saved. Restarting local playback…", false);
                        this.local = this.backend.local_status();
                    }
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn start_local(&mut self, cx: &mut Context<Self>) {
        self.backend.local.start();
        self.set_toast("Starting local playback…", false);
        cx.notify();
    }

    pub(in crate::ui::app) fn open_drawer(&mut self, cx: &mut Context<Self>) {
        self.drawer_open = true;
        self.drawer_seq = self.drawer_seq.wrapping_add(1);
        self.device_menu_open = false;
        self.track_menu = None;
        cx.notify();
    }

    pub(in crate::ui::app) fn close_drawer(&mut self, cx: &mut Context<Self>) {
        self.drawer_open = false;
        cx.notify();
    }
}
