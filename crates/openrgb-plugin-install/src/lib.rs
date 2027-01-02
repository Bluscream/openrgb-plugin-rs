//! Lets a plugin offer to install one of its sister plugins, e.g. the battery plugin the Home
//! Assistant plugin it sends its values to.
//!
//! Only the plugins listed in [`KnownPlugin`] can be installed, only from their own release
//! pages, and only after the user clicked "Install automatically" in the dialog: [`install`]
//! needs a [`Consent`], which only [`Prompt::answer`] hands out.
//!
//! ```
//! use std::sync::atomic::AtomicBool;
//! use openrgb_plugin_core::{Host, LogLevel, ui::Event};
//! use openrgb_plugin_install::{Choice, KnownPlugin, Prompt, State, install, state};
//!
//! fn checkbox_ticked(host: &Host) -> Option<Prompt> {
//!     (state(host, KnownPlugin::HomeAssistant) == State::Missing)
//!         .then(|| Prompt::open(host, KnownPlugin::HomeAssistant, "It sends the values on."))
//! }
//!
//! /// Set in Plugin::unload, which then joins the thread.
//! static CANCEL: AtomicBool = AtomicBool::new(false);
//!
//! // From Plugin::on_ui_event, while a prompt is open:
//! fn on_ui_event(host: &Host, prompt: &mut Prompt, event: &Event) {
//!     match prompt.answer(host, event) {
//!         Some(Choice::Automatic(consent)) => {
//!             let host = host.clone();
//!             // Downloads: never on the GUI thread.
//!             std::thread::spawn(move || match install(&host, consent, &CANCEL) {
//!                 Ok(done) => host.log(LogLevel::Info, done.to_string()),
//!                 Err(why) => host.log(LogLevel::Error, why.to_string()),
//!             });
//!         }
//!         Some(Choice::Manual) => {}  // the release page was opened
//!         Some(Choice::No) => {}      // untick the checkbox
//!         None => {}                  // some other event
//!     }
//! }
//! ```

mod fetch;
mod install;
mod known;
mod prompt;

pub use install::{Error, Installed, install};
pub use known::{KnownPlugin, State, state};
pub use prompt::{Choice, Consent, Prompt};
