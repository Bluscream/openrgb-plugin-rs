//! Desktop notifications: what a plugin can send, and the limit that keeps a plugin in a loop
//! from flooding the desktop.

use serde::Serialize;
use std::time::{Duration, Instant};

/// Longest title in UTF-16 units; Windows cuts longer ones without a sign.
const MAX_TITLE: usize = 63;
/// Longest text in UTF-16 units, for the same reason.
const MAX_TEXT: usize = 255;

/// Notifications a plugin may send at once.
pub(crate) const BURST: u32 = 3;
/// After a burst, one more is allowed each time this has passed.
pub(crate) const REFILL: Duration = Duration::from_secs(20);

/// How important a [`Notification`] is; decides its icon and, on Linux, its urgency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Something the user may like to know.
    #[default]
    Info,
    /// Something needs attention soon.
    Warning,
    /// Something failed. Linux desktops may keep these on screen until they are dismissed.
    Error,
}

/// A desktop notification, shown by [`crate::Host::notify`].
///
/// Plain text, no markup. Titles longer than 63 and texts longer than 255 UTF-16 units (the
/// limits on Windows) are shortened with "…".
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[non_exhaustive]
pub struct Notification {
    /// First line. The desktop shows the notification as coming from OpenRGB, so say which
    /// plugin it is; empty for the plugin's name.
    pub title: String,
    /// The message.
    pub text: String,
    /// Importance.
    pub severity: Severity,
}

impl Notification {
    /// A notification with any severity.
    #[must_use]
    pub fn new(severity: Severity, title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            severity,
        }
    }

    /// An informational notification.
    #[must_use]
    pub fn info(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(Severity::Info, title, text)
    }

    /// A warning.
    #[must_use]
    pub fn warning(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(Severity::Warning, title, text)
    }

    /// An error.
    #[must_use]
    pub fn error(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(Severity::Error, title, text)
    }

    /// The notification as it is sent, or `None` when there is nothing to show.
    pub(crate) fn cleaned(&self) -> Option<Self> {
        let clean = Self {
            title: shorten(&one_line(&self.title), MAX_TITLE),
            text: shorten(&printable(&self.text), MAX_TEXT),
            severity: self.severity,
        };
        (!clean.title.is_empty() || !clean.text.is_empty()).then_some(clean)
    }
}

/// Why a notification was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NotifyError {
    /// Title and text are both empty.
    #[error("the notification is empty")]
    Empty,
    /// The plugin sent too many in a short time (see [`crate::Host::notify`]).
    #[error("too many notifications in a short time")]
    TooMany,
    /// The plugin is being unloaded or OpenRGB is quitting.
    #[error("the plugin is being unloaded")]
    Unloading,
    /// OpenRGB runs without a graphical interface.
    #[error("OpenRGB cannot show notifications")]
    Unavailable,
}

/// Control characters become spaces, line breaks stay.
fn printable(s: &str) -> String {
    let s: String = s
        .replace("\r\n", "\n")
        .chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect();
    s.trim().to_owned()
}

fn one_line(s: &str) -> String {
    printable(s).replace('\n', " ")
}

/// Cuts to `max` UTF-16 units, never inside a character, and marks the cut.
fn shorten(s: &str, max: usize) -> String {
    if s.encode_utf16().count() <= max {
        return s.to_owned();
    }
    let mut units = 1; // the ellipsis
    let mut out: String = s
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= max
        })
        .collect();
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

/// What the limiter says about one notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Send,
    /// Dropped; `first` for the first one since the last that was sent.
    Drop {
        first: bool,
    },
}

/// Allows [`BURST`] notifications at once, then one per [`REFILL`].
#[derive(Debug)]
struct Limiter {
    tokens: u32,
    /// When the token being refilled started to refill.
    since: Option<Instant>,
    dropping: bool,
}

impl Limiter {
    const fn new() -> Self {
        Self {
            tokens: BURST,
            since: None,
            dropping: false,
        }
    }

    fn check(&mut self, now: Instant) -> Verdict {
        while let Some(since) = self.since
            && now.saturating_duration_since(since) >= REFILL
        {
            self.tokens += 1;
            self.since = (self.tokens < BURST).then(|| since + REFILL);
        }
        if self.tokens == 0 {
            let first = !self.dropping;
            self.dropping = true;
            return Verdict::Drop { first };
        }
        self.tokens -= 1;
        self.since = self.since.or(Some(now));
        self.dropping = false;
        Verdict::Send
    }
}

/// State behind [`crate::Host::notify`].
#[derive(Debug)]
pub(crate) struct Gate {
    /// The plugin's name, for the log.
    pub(crate) plugin: String,
    open: bool,
    limiter: Limiter,
}

impl Gate {
    pub(crate) const fn new(plugin: String) -> Self {
        Self {
            plugin,
            open: true,
            limiter: Limiter::new(),
        }
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    /// Forgets what was sent; a closed gate stays closed.
    pub(crate) fn refill(&mut self) {
        self.limiter = Limiter::new();
    }

    pub(crate) fn check(&mut self, now: Instant) -> Option<Verdict> {
        self.open.then(|| self.limiter.check(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_is_allowed_then_one_per_interval() {
        let mut l = Limiter::new();
        let start = Instant::now();
        for _ in 0..BURST {
            assert_eq!(l.check(start), Verdict::Send);
        }
        assert_eq!(l.check(start), Verdict::Drop { first: true });
        assert_eq!(l.check(start), Verdict::Drop { first: false });
        let just_before = start + Duration::from_millis(19_999);
        assert_eq!(l.check(just_before), Verdict::Drop { first: false });
        assert_eq!(l.check(start + REFILL), Verdict::Send);
        assert_eq!(l.check(start + REFILL), Verdict::Drop { first: true });
    }

    #[test]
    fn a_loop_gets_no_more_than_the_limit() {
        let mut l = Limiter::new();
        let start = Instant::now();
        let sent = (0..60_000)
            .filter(|ms| l.check(start + Duration::from_millis(*ms)) == Verdict::Send)
            .count();
        assert_eq!(sent, BURST as usize + 2, "one minute of calls every ms");
    }

    #[test]
    fn tokens_do_not_pile_up_while_quiet() {
        let mut l = Limiter::new();
        let start = Instant::now();
        assert_eq!(l.check(start), Verdict::Send);
        let later = start + REFILL * 1000;
        let sent = (0..10).filter(|_| l.check(later) == Verdict::Send).count();
        assert_eq!(sent, BURST as usize);
    }

    #[test]
    fn long_texts_are_shortened_between_characters() {
        let n = Notification::info("t".repeat(80), "😀".repeat(200))
            .cleaned()
            .unwrap();
        assert_eq!(n.title.encode_utf16().count(), MAX_TITLE);
        assert!(n.title.ends_with("t…"));
        assert!(n.text.encode_utf16().count() <= MAX_TEXT);
        assert!(n.text.ends_with("😀…"));
        let exact = "x".repeat(MAX_TEXT);
        assert_eq!(
            Notification::info("", &exact).cleaned().unwrap().text,
            exact
        );
    }

    #[test]
    fn control_characters_are_removed_and_empty_ones_rejected() {
        let n = Notification::warning(" a\nb\0 ", "line 1\r\nline\t2\u{7}")
            .cleaned()
            .unwrap();
        assert_eq!(n.title, "a b");
        assert_eq!(n.text, "line 1\nline 2");
        assert_eq!(Notification::error(" \n", "\0").cleaned(), None);
        assert!(Notification::info("only a title", "").cleaned().is_some());
    }
}
