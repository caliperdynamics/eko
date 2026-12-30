use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Hello,
    DailyFile,
    Preview,
    Folder,
    Goodbye,
}

pub const SAMPLE_TIME: &str = "09:14";
pub const SAMPLE_TEXT: &str = "Walked to the market early. The air was cool.";

impl Page {
    pub fn message(self, replay: bool, compact: bool) -> &'static str {
        use Page::*;
        match (self, compact) {
            (Hello, false) => "Hey, I'm Eko.\n\nI'm here to help you remember your days.",
            (DailyFile, false) => {
                "This is how it works.\n\nEvery day I create a new journal for you.\nYou simply log your thoughts. I add them to\nyour journal with a timestamp. Your journal\nlives locally on your system as JSONL files."
            }
            (DailyFile, true) => "One JSONL file per day. A timestamp for every entry.",
            (Preview, false) => "This is how an entry is logged in your\njournal.",
            (Preview, true) => "An entry is logged.",
            (Folder, _) if replay => "Here's where I keep your journal.",
            (Folder, _) => "Where should I keep your journal?",
            (Goodbye, false) => {
                "You're all set.\n\nRun eko in your terminal\nto start journaling.\n\nSee you. :)"
            }
            (Hello, true) => "Hey, I'm Eko. I help you remember your days.",
            (Goodbye, true) => "Run eko to start journaling.\nSee you. :)",
        }
    }
}

pub struct Speech {
    started: Instant,
    pub revealed: usize,
    pub arrow: bool,
}

impl Default for Speech {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            revealed: 1,
            arrow: true,
        }
    }
}

impl Speech {
    pub fn speaking(&self) -> bool {
        self.revealed != usize::MAX
    }

    pub fn finish(&mut self) {
        self.revealed = usize::MAX;
        self.arrow = true;
    }

    pub fn advance(&mut self, message: &str) -> bool {
        let elapsed = self.started.elapsed().as_millis() as usize;
        if self.speaking() {
            let count = 1 + elapsed / 22;
            if count >= message.chars().count() {
                self.finish();
                return true;
            }
            return std::mem::replace(&mut self.revealed, count) != count;
        }
        let arrow = (elapsed / 600).is_multiple_of(2);
        std::mem::replace(&mut self.arrow, arrow) != arrow
    }

    pub fn interval(&self) -> Duration {
        Duration::from_millis(if self.speaking() { 22 } else { 100 })
    }
}
