//! Waking up a server that its host stopped.
//!
//! The player opens the server's page in a browser, because the host may only
//! start it for one. The app meanwhile asks the server now and then whether it
//! is up, and then loads what is on screen again.

use std::time::Duration;

use crate::Core;
use crate::client::ApiClient;
use crate::client::trouble::{NotFound, Trouble};
use crate::refresh::{Job, Showing};

const ASK_EVERY: Duration = Duration::from_secs(5);

/// Enough for a check in the browser and a slow start.
const GIVE_UP: Duration = Duration::from_secs(5 * 60);

/// A server that is not up, for a button that wakes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wake {
    pub trouble: Trouble,
    /// The page to open in a browser. It says "Server Good" once it is up.
    pub page: String,
    /// The app is waiting for it.
    pub waiting: bool,
}

impl Core {
    /// The server that needs waking, if there is one.
    pub fn wake(&self) -> Option<Wake> {
        let (client, trouble) = match &self.not_connected {
            Some((client, trouble)) => (client, *trouble),
            None => (&self.client, self.client.trouble()?),
        };
        Some(Wake {
            trouble,
            page: client.health_url(),
            waiting: self.refreshes.waking.is_some(),
        })
    }

    /// Remember the outcome of [`ApiClient::find_server`], so that a server
    /// that was not up can be woken before the app uses it.
    pub fn note_not_found(&mut self, not_found: &NotFound) {
        self.forget_not_found();
        if let NotFound::Unavailable { base_url, trouble } = not_found {
            self.not_connected = Some((ApiClient::for_server(base_url.clone()), *trouble));
        }
    }

    /// Go back to the server that the app uses.
    pub fn forget_not_found(&mut self) {
        if self.not_connected.take().is_some() {
            self.refreshes.waking = None;
        }
    }

    /// Wait in the background until the server is up. The caller opens
    /// [`Wake::page`] in a browser. See [`crate::Refreshed::awake`].
    pub fn wait_for_server(&mut self) {
        if self.refreshes.waking.is_some() {
            return;
        }
        let client = match &self.not_connected {
            Some((client, _)) => client.clone(),
            None => self.client.clone(),
        };
        self.refreshes.waking = Some(Job::start_within(GIVE_UP, &self.rt, async move {
            while !client.check_health().await {
                tokio::time::sleep(ASK_EVERY).await;
            }
            Ok(())
        }));
    }

    /// Returns whether the server has just come up.
    pub(crate) fn poll_waking(&mut self, showing: Showing) -> bool {
        // A request of the player can get through before the next question.
        let up = self.not_connected.is_none() && self.client.trouble().is_none();
        let done = match &self.refreshes.waking {
            None => return false,
            Some(_) if up => Ok(()),
            Some(job) => match job.poll() {
                Some(done) => done,
                None => return false,
            },
        };
        self.refreshes.waking = None;
        if done.is_err() {
            self.status_msg =
                "The server did not start within 5 minutes. Its host may have a problem.".into();
            return false;
        }
        self.not_connected = None;
        self.status_msg = "The server is up again.".into();
        if showing.sheet {
            self.refresh_sheet();
        } else if showing.character_list {
            self.refresh_characters();
        }
        true
    }
}
