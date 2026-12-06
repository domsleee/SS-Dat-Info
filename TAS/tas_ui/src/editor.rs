use crate::panels::input_script::InputEvent;
use crate::panels::timeline::TimelineEdit;
use crate::script_watch::ScriptWatch;
use crate::ui_log::UiLog;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Edit {
    pub(crate) events: Vec<InputEvent>,
    pub(crate) commit: bool,
    pub(crate) label: String,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) enum PendingEdit {
    #[default]
    None,
    Ready(Edit),
    WaitingForStop(Edit),
}

#[derive(Default)]
pub(crate) struct Editor {
    pub(crate) timeline: TimelineEdit,
    pub(crate) pending: PendingEdit,
    pub(crate) script_watch: Option<ScriptWatch>,
}

impl Editor {
    pub(crate) fn detach(&mut self) {
        self.script_watch = None;
        self.pending = PendingEdit::None;
        self.timeline = TimelineEdit::default();
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.pending != PendingEdit::None
    }

    pub(crate) fn queue(&mut self, edit: Edit) {
        self.pending = match self.pending {
            PendingEdit::WaitingForStop(_) => PendingEdit::WaitingForStop(edit),
            _ => PendingEdit::Ready(edit),
        };
    }

    pub(crate) fn wait_for_stop(&mut self) -> bool {
        match std::mem::take(&mut self.pending) {
            PendingEdit::Ready(edit) => {
                self.pending = PendingEdit::WaitingForStop(edit);
                true
            }
            other => {
                self.pending = other;
                false
            }
        }
    }

    pub(crate) fn take_pending(&mut self) -> Option<Edit> {
        match std::mem::take(&mut self.pending) {
            PendingEdit::None => None,
            PendingEdit::Ready(edit) | PendingEdit::WaitingForStop(edit) => Some(edit),
        }
    }

    pub(crate) fn watch_script(&mut self, path: std::path::PathBuf, script: String) {
        self.script_watch = Some(ScriptWatch::new(path, script));
    }

    pub(crate) fn poll_script(&mut self, log: &mut UiLog) {
        let Some(result) = self.script_watch.as_mut().and_then(|watch| watch.poll()) else {
            return;
        };
        match result {
            Ok(events) => {
                let n = events.len();
                self.queue(Edit {
                    events,
                    commit: true,
                    label: "Loaded inputs from script".to_string(),
                });
                log.push(format!("[script] reloaded {} inputs", n));
            }
            Err(e) => log.push(format!("[script] reload failed: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(label: &str) -> Edit {
        Edit {
            events: Vec::new(),
            commit: true,
            label: label.into(),
        }
    }

    #[test]
    fn a_newer_edit_waits_for_the_stop_already_sent() {
        let mut editor = Editor::default();
        editor.queue(edit("a"));
        assert!(editor.wait_for_stop());
        editor.queue(edit("b"));
        assert!(!editor.wait_for_stop(), "no second STOP");
        assert_eq!(editor.take_pending(), Some(edit("b")));
        assert!(!editor.has_pending());
    }
}
