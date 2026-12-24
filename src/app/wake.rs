//! `F5` opens the page of a sleeping server in the browser, which wakes it.

use std::io;
use std::process::{Command, Stdio};

use crossterm::event::KeyCode;

use super::App;

pub const KEY: KeyCode = KeyCode::F(5);

impl App {
    /// Open the server's page, and load again once the server is up.
    pub fn wake_server(&mut self) {
        let Some(wake) = self.wake() else { return };
        self.core.wait_for_server();
        // The address helps where no browser can open, such as over SSH.
        self.status_msg = match (self.open_page)(&wake.page) {
            Ok(()) => format!("Opened {} in your browser.", wake.page),
            Err(_) => format!("Open {} in a browser.", wake.page),
        };
    }
}

pub fn open_in_browser(page: &str) -> io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    let mut opener = command
        .arg(page)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || opener.wait());
    Ok(())
}
