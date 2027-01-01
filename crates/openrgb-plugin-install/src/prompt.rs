//! The dialog that asks whether to install a plugin.

use crate::KnownPlugin;
use openrgb_plugin_core::Host;
use openrgb_plugin_core::ui::{Event, Form, Item, Window};

/// Proof that the user clicked "Install automatically" for this plugin. Used up by
/// [`crate::install`].
#[derive(Debug)]
pub struct Consent(pub(crate) KnownPlugin);

/// The user's answer.
#[derive(Debug)]
pub enum Choice {
    /// Install it: pass the consent to [`crate::install`], on a thread of its own.
    Automatic(Consent),
    /// The user installs it by hand; its release page was opened.
    Manual,
    /// Not wanted, or the dialog was closed.
    No,
}

/// An open dialog. Keep it and pass it every UI event until it answers.
#[derive(Debug)]
pub struct Prompt {
    plugin: KnownPlugin,
    window: String,
    answered: bool,
}

impl Prompt {
    /// Shows the dialog. `why` is a sentence on what the plugin is needed for.
    #[must_use]
    pub fn open(host: &Host, plugin: KnownPlugin, why: &str) -> Self {
        let window = format!("sdk.install.{}", plugin.settings_key());
        let button = |action: &str, label: &str| Item::Button {
            id: format!("{window}.{action}"),
            label: label.to_owned(),
        };
        let text = format!(
            "The plugin \"{}\" is not installed. {why}\n\nInstalling automatically downloads the \
             latest release from\n{}\nand checks it. OpenRGB has to be restarted afterwards.",
            plugin.name(),
            plugin.release_page()
        );
        host.open_window(&Window {
            id: window.clone(),
            title: format!("Install {}?", plugin.name()),
            modal: false,
            form: Form {
                items: vec![
                    Item::Label {
                        id: String::new(),
                        text,
                    },
                    Item::Columns {
                        stretch: false,
                        items: vec![
                            button("auto", "Install automatically"),
                            button("manual", "Open the release page"),
                            button("no", "No"),
                        ],
                    },
                ],
            },
            ..Window::default()
        });
        Self {
            plugin,
            window,
            answered: false,
        }
    }

    /// The user's answer, if `event` is one. Answers once; the dialog closes itself.
    pub fn answer(&mut self, host: &Host, event: &Event) -> Option<Choice> {
        if self.answered {
            return None;
        }
        let choice = if event.id == self.window && event.event == "closed" {
            Choice::No
        } else {
            let action = event.id.strip_prefix(&self.window)?.strip_prefix('.')?;
            match (action, event.event.as_str()) {
                ("auto", "clicked") => Choice::Automatic(Consent(self.plugin)),
                ("manual", "clicked") => {
                    host.open_url(&self.plugin.release_page());
                    Choice::Manual
                }
                ("no", "clicked") => Choice::No,
                _ => return None,
            }
        };
        self.answered = true;
        host.close_window(&self.window);
        Some(choice)
    }
}
