use crate::session::SharedMutex;

const REPEAT: i64 = 40;

pub(in crate::modules) struct Feedback {
    text: String,
    at: i64,
}

impl Feedback {
    pub const NEW: Feedback = Feedback {
        text: String::new(),
        at: i64::MIN,
    };

    pub fn status(&mut self, shared: &SharedMutex, now: i64, text: impl Into<String>) {
        let text = text.into();
        if self.text != text || now.saturating_sub(self.at) >= REPEAT {
            self.event(shared, now, text);
        }
    }

    pub fn once(&mut self, shared: &SharedMutex, now: i64, text: impl Into<String>) {
        let text = text.into();
        if self.text != text {
            self.event(shared, now, text);
        }
    }

    pub fn event(&mut self, shared: &SharedMutex, now: i64, text: impl Into<String>) {
        self.text = text.into();
        self.at = now;
        let spans = vec![crate::text::Span::new(self.text.clone())];
        shared.lock().unwrap().session.set_action_bar(spans);
    }
}
