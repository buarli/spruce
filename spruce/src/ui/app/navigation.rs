use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn clear_search(&mut self, cx: &mut Context<Self>) {
        if self.search_query.is_empty() && !self.search_loading {
            return;
        }
        self.search_query.clear();
        self.search_loading = false;
        self.search_results = SearchResults::default();
        cx.notify();
    }

    pub(in crate::ui::app) fn submit_search(&mut self, query: String, cx: &mut Context<Self>) {
        let query = query.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.search_query = query.clone();
        self.search_loading = true;
        self.search_results = SearchResults::default();
        self.navigate(View::Search, cx);
        cx.notify();
        let backend = self.backend.clone();
        let for_task = query.clone();
        tasks::spawn(
            cx,
            move || backend.search(&for_task),
            move |this, result, cx| {
                if this.search_query != query {
                    return;
                }
                this.search_loading = false;
                match result {
                    Ok(results) => this.search_results = results,
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn navigate(&mut self, view: View, cx: &mut Context<Self>) {
        if self.view == view {
            if let View::Detail { kind, id } = view {
                if self.detail_key.as_deref() != Some(&format!("{kind}:{id}")) {
                    self.load_detail(kind, id, cx);
                }
            }
            return;
        }
        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }
        self.history.push(view.clone());
        self.history_index = self.history.len() - 1;
        self.view = view;
        self.device_menu_open = false;
        self.track_menu = None;
        if let View::Detail { kind, id } = self.current_view() {
            self.load_detail(kind, id, cx);
        } else if self.view == View::Queue {
            self.refresh_queue(cx);
        }
        cx.notify();
    }

    pub(in crate::ui::app) fn current_view(&self) -> View {
        self.view.clone()
    }

    pub(in crate::ui::app) fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.history_index == 0 {
            return;
        }
        self.history_index -= 1;
        self.view = self.history[self.history_index].clone();
        self.device_menu_open = false;
        self.track_menu = None;
        if let View::Detail { kind, id } = self.current_view() {
            self.load_detail(kind, id, cx);
        } else if self.view == View::Queue {
            self.refresh_queue(cx);
        }
        cx.notify();
    }

    pub(in crate::ui::app) fn go_forward(&mut self, cx: &mut Context<Self>) {
        if self.history_index + 1 >= self.history.len() {
            return;
        }
        self.history_index += 1;
        self.view = self.history[self.history_index].clone();
        self.device_menu_open = false;
        self.track_menu = None;
        if let View::Detail { kind, id } = self.current_view() {
            self.load_detail(kind, id, cx);
        } else if self.view == View::Queue {
            self.refresh_queue(cx);
        }
        cx.notify();
    }

    pub(in crate::ui::app) fn open_detail(&mut self, kind: impl Into<String>, id: impl Into<String>, cx: &mut Context<Self>) {
        let kind = kind.into();
        let id = id.into();
        self.navigate(View::Detail { kind, id }, cx);
    }

    pub(in crate::ui::app) fn load_detail(&mut self, kind: String, id: String, cx: &mut Context<Self>) {
        let key = format!("{kind}:{id}");
        if self.detail_key.as_deref() == Some(&key) && (self.detail.is_some() || self.detail_loading) {
            return;
        }
        self.detail_key = Some(key.clone());
        self.detail = None;
        self.detail_loading = true;
        cx.notify();
        let backend = self.backend.clone();
        let for_task_kind = kind.clone();
        let for_task_id = id.clone();
        tasks::spawn(
            cx,
            move || backend.detail(&for_task_kind, (!for_task_id.is_empty()).then_some(for_task_id.as_str())),
            move |this, result, cx| {
                if this.detail_key.as_deref() != Some(&key) {
                    return;
                }
                this.detail_loading = false;
                match result {
                    Ok(detail) => this.detail = Some(detail),
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }
}
