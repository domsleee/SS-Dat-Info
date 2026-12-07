use std::io::Write;

const CAP: usize = 500;
const DRAIN: usize = 100;

#[derive(Default)]
pub struct UiLog {
    lines: Vec<String>,
    file: Option<std::fs::File>,
    persisted: usize,
}

impl UiLog {
    pub fn new(dir: &std::path::Path) -> Self {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("tas_ui.log"))
            .ok();
        Self {
            lines: Vec::new(),
            file,
            persisted: 0,
        }
    }

    pub fn push(&mut self, msg: impl AsRef<str>) {
        let ts = chrono::Local::now().format("%H:%M:%S");
        self.lines.push(format!("[{}] {}", ts, msg.as_ref()));
        if self.lines.len() > CAP {
            self.lines.drain(..DRAIN);
            self.persisted = self.persisted.saturating_sub(DRAIN);
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.persisted = 0;
    }

    pub fn flush_to_file(&mut self) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        if self.persisted >= self.lines.len() {
            return;
        }
        for line in &self.lines[self.persisted..] {
            let _ = writeln!(file, "{}", line);
        }
        let _ = file.flush();
        self.persisted = self.lines.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_applies_and_clear_resets_the_mirror_cursor() {
        let mut log = UiLog::default();
        for i in 0..(CAP + 1) {
            log.push(i.to_string());
        }
        assert_eq!(log.lines().len(), CAP + 1 - DRAIN);
        assert!(log.lines()[0].ends_with(&format!("] {}", DRAIN)));
        log.flush_to_file();
        log.clear();
        assert!(log.lines().is_empty());
        assert_eq!(log.persisted, 0);
    }
}
