use eframe::egui;

#[cfg(test)]
thread_local! {
    static RECTS: std::cell::RefCell<std::collections::HashMap<String, egui::Rect>> =
        Default::default();
}

pub(crate) fn tag(response: &egui::Response, name: &str) {
    tag_with(response, || name.to_string());
}

pub(crate) fn tag_with(response: &egui::Response, name: impl FnOnce() -> String) {
    #[cfg(test)]
    RECTS.with(|r| r.borrow_mut().insert(name(), response.rect));
    #[cfg(not(test))]
    let _ = (response, name);
}

#[cfg(test)]
pub(crate) fn clear() {
    RECTS.with(|r| r.borrow_mut().clear());
}

#[cfg(test)]
pub(crate) fn rect(name: &str) -> Option<egui::Rect> {
    RECTS.with(|r| r.borrow().get(name).copied())
}
