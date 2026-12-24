//! The thread that owns [`Core`]. Its calls wait for the server, so the screens
//! send it commands and get back a [`View`].

use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use adventure_sheet_core::client::trouble::NotFound;
use adventure_sheet_core::client::{ApiClient, BUILT_IN_BASE_URL, DEFAULT_BASE_URL};
use adventure_sheet_core::sheet::actions_view::FeatureRow;
use adventure_sheet_core::sheet::dice::{RollKind, RollRequest};
use adventure_sheet_core::utils::{server, storage};
use adventure_sheet_core::{Core, Showing};
use tokio::sync::watch;
use uuid::Uuid;

use crate::dice::Dice;
use crate::downloads::{Downloads, News};
use crate::theme::{Choice, Look};
use crate::view::{self, Screen, Slots, SpellKey, View};

/// How often to look for data that is loading in the background.
const REFRESH_POLL: Duration = Duration::from_millis(150);
/// Results kept for the player to look back at.
const LOG_LEN: usize = 5;

#[derive(Debug)]
pub enum Command {
    /// Use the server at this address, once it answers.
    Connect(String),
    ChangeServer,
    KeepServer,
    /// The player opened the page of a sleeping server: wait until it is up.
    WaitForServer,
    Login {
        email: String,
        password: String,
    },
    Logout,
    Open(Uuid),
    CloseSheet,
    Refresh,
    TakeDamage(i32),
    Heal(i32),
    GainTempHp(i32),
    ToggleInspiration,
    /// How many death saves succeeded, or failed.
    MarkDeathSaves {
        success: bool,
        marks: u8,
    },
    ToggleCondition(&'static str),
    Rest {
        long: bool,
    },
    /// Spend (-1) or get back (1) a use of a feature.
    ChangeUses(Box<FeatureRow>, i32),
    SpendSlot(Slots),
    RecoverSlot(Slots),
    TogglePrepared(SpellKey),
    ToggleConcentration(i32),
    /// By the id in the inventory.
    ToggleEquipped(i32),
    ToggleAttuned(i32),
    ChangeQuantity(i32, i32),
    /// The kind of coin and how many to add.
    ChangeCoins(usize, i32),
    SaveNotes(String),
    /// Roll over a table of this size in pixels.
    Roll(Box<RollRequest>, (f32, f32)),
    /// The dice of the roll with this number lie still.
    FinishRoll(u64),
    CloseDice,
    /// By its id. It is downloaded first if it is not on the phone.
    ChooseTheme(String),
    /// Leave out what moves, or not.
    SetCalm(bool),
    /// Look for new themes and a new version of the app.
    LookForNew,
    /// Download the new version of the app, or install it.
    Update,
    /// From a download in the background.
    News(Box<News>),
}

impl Command {
    /// What to show while it runs, if it can take a while.
    fn busy(&self) -> Option<&'static str> {
        match self {
            Self::Connect(_) => Some("Looking for the server. It can take a minute to wake up."),
            Self::Login { .. } => Some("Logging in. The first time takes longer."),
            Self::Open(_) => Some("Opening the character."),
            Self::TakeDamage(_)
            | Self::Heal(_)
            | Self::GainTempHp(_)
            | Self::ToggleInspiration
            | Self::MarkDeathSaves { .. }
            | Self::Rest { .. }
            | Self::ChangeUses(..)
            | Self::SpendSlot(_)
            | Self::RecoverSlot(_)
            | Self::TogglePrepared(_)
            | Self::ToggleEquipped(_)
            | Self::ToggleAttuned(_)
            | Self::ChangeQuantity(..)
            | Self::ChangeCoins(..)
            | Self::SaveNotes(_) => Some("Saving."),
            Self::ChangeServer
            | Self::KeepServer
            | Self::WaitForServer
            | Self::Logout
            | Self::CloseSheet
            | Self::ToggleCondition(_)
            | Self::ToggleConcentration(_)
            | Self::Roll(..)
            | Self::FinishRoll(_)
            | Self::CloseDice
            | Self::ChooseTheme(_)
            | Self::SetCalm(_)
            | Self::LookForNew
            | Self::Update
            | Self::News(_)
            | Self::Refresh => None,
        }
    }
}

/// The way to the worker, for the screens.
#[derive(Clone)]
pub struct Link {
    commands: Sender<Command>,
    views: watch::Receiver<View>,
}

impl Link {
    pub fn send(&self, command: Command) {
        // The worker only ends with the app.
        let _ = self.commands.send(command);
    }

    pub fn views(&self) -> watch::Receiver<View> {
        self.views.clone()
    }
}

/// The worker of this app. Android can start the screens again while the app
/// still runs; they then find the open character as it was.
pub fn link() -> Link {
    static LINK: OnceLock<Link> = OnceLock::new();
    LINK.get_or_init(start).clone()
}

fn start() -> Link {
    let (commands, received) = channel();
    let (show, views) = watch::channel(View::default());
    let to_worker = commands.clone();
    std::thread::spawn(move || {
        if let Err(problem) = run(&received, to_worker, &show) {
            show.send_modify(|view| {
                view.busy = None;
                view.message = problem;
            });
        }
    });
    Link { commands, views }
}

fn run(
    commands: &Receiver<Command>,
    to_worker: Sender<Command>,
    show: &watch::Sender<View>,
) -> Result<(), String> {
    crate::folder::choose()?;
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let mut style = Style::load(Downloads::new(rt.handle().clone(), to_worker));
    style.downloads.look();
    show.send_modify(|view| {
        view.look = style.look.clone();
        view.busy = Some("Loading your characters.");
    });
    let mut worker = Worker::start(rt.handle().clone(), style);
    loop {
        worker.publish(show, None);
        let command = if worker.core.refreshing() {
            match commands.recv_timeout(REFRESH_POLL) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        } else {
            match commands.recv() {
                Ok(command) => Some(command),
                Err(_) => return Ok(()),
            }
        };
        if let Some(command) = command {
            if let Some(busy) = command.busy() {
                worker.core.status_msg.clear();
                worker.publish(show, Some(busy));
            }
            worker.handle(command);
        }
        worker.poll();
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// `back` is where the player came from, if there is a server already.
    Server {
        back: Option<Back>,
    },
    Login,
    Characters,
    Sheet,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Back {
    Login,
    Characters,
}

/// How the app looks, and what it downloads for that.
struct Style {
    look: Look,
    /// A theme that the player chose and that is not on the phone. It is put on as
    /// soon as it is.
    wanted: Option<String>,
    downloads: Downloads,
}

impl Style {
    fn load(downloads: Downloads) -> Self {
        let mut style = Self {
            look: Look::default(),
            wanted: None,
            downloads,
        };
        if let Some(choice) = Choice::load() {
            style.look.calm = choice.calm;
            match style.downloads.theme(&choice.theme) {
                Some(theme) => style.look.theme = theme,
                None => style.wanted = Some(choice.theme),
            }
        }
        style
    }

    fn save(&self) -> Result<(), String> {
        let theme = self.wanted.as_ref().unwrap_or(&self.look.theme.id);
        let choice = Choice {
            theme: theme.clone(),
            calm: self.look.calm,
        };
        let saved = choice.save();
        saved.map_err(|e| format!("Could not save how the app looks: {e}"))
    }

    fn choose(&mut self, id: String) -> Result<(), String> {
        match self.downloads.theme(&id) {
            Some(theme) => {
                self.look.theme = theme;
                self.wanted = None;
                self.save()
            }
            None => {
                self.downloads.get_theme(&id);
                self.wanted = Some(id);
                Ok(())
            }
        }
    }

    fn hear(&mut self, news: News) -> Result<(), String> {
        let listed = matches!(news, News::Themes(Ok(_)));
        if let Some(theme) = self.downloads.hear(news)? {
            // Also a new version of the theme that is on.
            if self.wanted.as_ref() == Some(&theme.id) {
                return self.choose(theme.id.clone());
            }
            if self.look.theme.id == theme.id {
                self.look.theme = theme;
            }
        } else if listed && let Some(id) = &self.wanted {
            self.downloads.get_theme(id);
        }
        Ok(())
    }
}

struct Worker {
    core: Core,
    place: Place,
    dice: Option<Dice>,
    /// How many rolls there were, which numbers them.
    rolls: u64,
    /// The last results, newest first.
    roll_log: Vec<String>,
    style: Style,
    /// The address that was tried last.
    typed: String,
}

impl Worker {
    fn new(core: Core, place: Place, style: Style) -> Self {
        Self {
            core,
            place,
            dice: None,
            rolls: 0,
            roll_log: Vec::new(),
            style,
            typed: String::new(),
        }
    }

    fn start(rt: tokio::runtime::Handle, style: Style) -> Self {
        let saved = storage::load_config().server_url;
        let url = saved
            .as_deref()
            .or(BUILT_IN_BASE_URL)
            .and_then(|url| server::normalize(url).ok());
        match url {
            Some(url) => {
                let (core, place) = Self::on_server(url, rt);
                Self::new(core, place, style)
            }
            None => Self::new(
                Core::new(ApiClient::for_server(DEFAULT_BASE_URL.into()), rt),
                Place::Server { back: None },
                style,
            ),
        }
    }

    /// A fresh `Core`, so nothing of another server is shown or sent here.
    fn on_server(url: String, rt: tokio::runtime::Handle) -> (Core, Place) {
        let mut core = Core::new(ApiClient::for_server(url), rt);
        let place = if core.restore_session() {
            core.status_msg.clear();
            Place::Characters
        } else {
            Place::Login
        };
        (core, place)
    }

    fn handle(&mut self, command: Command) {
        let core = &mut self.core;
        match command {
            Command::Connect(address) => self.connect(&address),
            Command::ChangeServer => {
                core.status_msg.clear();
                let back = match self.place {
                    Place::Login => Back::Login,
                    Place::Characters => Back::Characters,
                    Place::Server { .. } | Place::Sheet => return,
                };
                self.place = Place::Server { back: Some(back) };
            }
            Command::WaitForServer => core.wait_for_server(),
            Command::KeepServer => {
                core.status_msg.clear();
                core.forget_not_found();
                self.place = match self.place {
                    Place::Server {
                        back: Some(Back::Login),
                    } => Place::Login,
                    Place::Server {
                        back: Some(Back::Characters),
                    } => Place::Characters,
                    place => place,
                };
            }
            Command::Login { email, password } => {
                if core.login(email.trim().to_string(), password) {
                    self.place = Place::Characters;
                }
            }
            Command::Logout => {
                core.logout();
                core.characters.clear();
                core.active_character = None;
                self.place = Place::Login;
            }
            Command::Open(id) => {
                if core.open_character(id) {
                    // Nothing of what "loaded" says is news on the sheet.
                    core.status_msg.clear();
                    self.place = Place::Sheet;
                }
            }
            Command::CloseSheet => {
                if self.place == Place::Sheet {
                    core.save_open_sheet();
                    core.status_msg.clear();
                    self.dice = None;
                    self.roll_log.clear();
                    self.place = Place::Characters;
                }
            }
            Command::Refresh => {
                core.status_msg.clear();
                core.refresh_everything();
                self.style.downloads.look();
            }
            Command::TakeDamage(amount) => self.change(|core| {
                core.take_damage(amount);
            }),
            Command::Heal(amount) => self.change(|core| {
                core.heal(amount);
            }),
            Command::ToggleInspiration => self.change(Core::toggle_inspiration),
            Command::MarkDeathSaves { success, marks } => {
                self.change(|core| core.mark_death_saves(success, marks));
            }
            Command::GainTempHp(amount) => self.change(|core| {
                core.gain_temp_hp(amount);
            }),
            Command::ToggleCondition(name) => self.change(|core| core.toggle_condition(name)),
            Command::Rest { long: true } => self.change(Core::long_rest),
            Command::Rest { long: false } => self.change(Core::short_rest),
            Command::ChangeUses(feature, delta) => {
                self.change(|core| core.change_limited_use(*feature, delta));
            }
            Command::SpendSlot(slots) => self.change(|core| match slots.pact {
                true => core.change_pact_slots(slots.level - 1, 1),
                false => core.spend_spell_slot(slots.level - 1),
            }),
            Command::RecoverSlot(slots) => self.change(|core| match slots.pact {
                true => core.change_pact_slots(slots.level - 1, -1),
                false => core.recover_spell_slot(slots.level - 1),
            }),
            Command::TogglePrepared(key) => {
                self.change(|core| core.toggle_spell_prepared(key.spell, key.entry));
            }
            Command::ToggleConcentration(spell) => {
                self.change(|core| core.toggle_concentration(spell));
            }
            Command::ToggleEquipped(id) => {
                self.change_item(id, Core::toggle_inventory_equipped);
            }
            Command::ToggleAttuned(id) => {
                self.change_item(id, Core::toggle_inventory_attuned);
            }
            Command::ChangeQuantity(id, delta) => {
                self.change_item(id, |core, index| {
                    core.update_inventory_quantity(index, delta);
                });
            }
            Command::ChangeCoins(kind, delta) => {
                self.change(|core| core.adjust_currency(kind, delta));
            }
            Command::SaveNotes(text) => {
                // Never refused: the text would be lost.
                if self.place == Place::Sheet {
                    core.save_notes(&text);
                    core.save_open_sheet();
                }
            }
            Command::ChooseTheme(id) => {
                core.status_msg = self.style.choose(id).err().unwrap_or_default();
            }
            Command::SetCalm(calm) => {
                self.style.look.calm = calm;
                core.status_msg = self.style.save().err().unwrap_or_default();
            }
            Command::LookForNew => self.style.downloads.look(),
            Command::Update => {
                core.status_msg = self.style.downloads.update().err().unwrap_or_default();
            }
            Command::News(news) => {
                if let Err(problem) = self.style.hear(*news) {
                    core.status_msg = problem;
                }
            }
            Command::Roll(request, size) => self.roll(*request, size),
            Command::FinishRoll(serial) => {
                if self.dice.as_ref().is_some_and(|dice| dice.serial == serial) {
                    self.finish_roll();
                }
            }
            Command::CloseDice => {
                // Dice that still roll count too.
                let rolling = self.dice.as_ref().is_some_and(|d| d.effect.is_none());
                self.finish_roll();
                if let Some(dice) = self.dice.take()
                    && rolling
                {
                    self.core.status_msg = dice.summary();
                }
            }
        }
    }

    fn roll(&mut self, request: RollRequest, size: (f32, f32)) {
        if self.place != Place::Sheet {
            return;
        }
        // The dice of a roll before this one count, also when they still move.
        self.finish_roll();
        self.core.status_msg.clear();
        if let RollKind::HitDie { size, .. } = request.kind
            && let Err(reason) = self.core.can_spend_hit_die(size)
        {
            self.dice = None;
            self.core.status_msg = reason;
            return;
        }
        self.rolls += 1;
        self.dice = Some(Dice::roll(
            request,
            size,
            self.style.look.theme.dice,
            self.rolls,
        ));
    }

    /// Apply what the roll changes, once.
    fn finish_roll(&mut self) {
        let Some(dice) = self.dice.as_mut().filter(|dice| dice.effect.is_none()) else {
            return;
        };
        let effect = match dice.request.kind {
            RollKind::DeathSave => self.core.apply_death_save(dice.natural.unwrap_or(0)),
            RollKind::HitDie { size, .. } => self.core.apply_hit_die(size, dice.total),
            _ => String::new(),
        };
        if !effect.is_empty() {
            self.core.save_open_sheet();
        }
        dice.effect = Some(effect);
        let result = format!("{} {}", dice.request.title, dice.total);
        self.roll_log.insert(0, result);
        self.roll_log.truncate(LOG_LEN);
    }

    /// Change the open character, and keep the change in the saved copy.
    fn change(&mut self, change: impl FnOnce(&mut Core)) {
        if self.place == Place::Sheet && !self.core.refuse_while_sheet_refreshes() {
            change(&mut self.core);
            self.core.save_open_sheet();
        }
    }

    fn change_item(&mut self, id: i32, change: impl FnOnce(&mut Core, usize)) {
        self.change(|core| {
            if let Some(index) = core.char_inventory.iter().position(|item| item.id == id) {
                change(core, index);
            }
        });
    }

    fn connect(&mut self, address: &str) {
        self.typed = address.to_string();
        let rt = self.core.rt.clone();
        let found = server::candidates(address)
            .map_err(NotFound::Other)
            .and_then(|urls| rt.block_on(ApiClient::find_server(&urls)))
            .and_then(|url| {
                storage::save_config(&storage::Config {
                    server_url: Some(url.clone()),
                })
                .map_err(|e| NotFound::Other(format!("Could not save the address: {e}")))?;
                Ok(url)
            });
        match found {
            Ok(url) => (self.core, self.place) = Self::on_server(url, rt),
            Err(problem) => {
                self.core.note_not_found(&problem);
                self.core.status_msg = problem.to_string();
            }
        }
    }

    fn poll(&mut self) {
        let refreshed = self.core.poll_refreshes(Showing {
            character_list: self.place == Place::Characters,
            sheet: self.place == Place::Sheet,
            compendium_unused: true,
        });
        // Go on with what the sleeping server kept the player from.
        if refreshed.awake && matches!(self.place, Place::Server { .. }) {
            self.connect(&self.typed.clone());
        }
        if self.place == Place::Sheet && self.core.spells_dirty {
            self.core.sync_always_prepared_spells();
            self.core.spells_dirty = false;
        }
    }

    fn publish(&self, show: &watch::Sender<View>, busy: Option<&'static str>) {
        let view = self.view(busy);
        show.send_if_modified(|shown| {
            let changed = *shown != view;
            *shown = view;
            changed
        });
    }

    fn view(&self, busy: Option<&'static str>) -> View {
        let core = &self.core;
        let url = core.client.base_url();
        let screen = match self.place {
            Place::Server { back } => Screen::Server {
                address: match back {
                    Some(_) => server::display(url).to_string(),
                    None => String::new(),
                },
                can_cancel: back.is_some(),
            },
            Place::Sheet => match view::sheet(core) {
                Some(sheet) => Screen::Sheet(Box::new(sheet)),
                None => Screen::Starting,
            },
            Place::Login => Screen::Login {
                server: server::display(url).to_string(),
                unencrypted: server::is_unencrypted(url),
            },
            Place::Characters => Screen::Characters {
                server: server::display(url).to_string(),
                characters: view::list(core),
            },
        };
        let saved_copy = match self.place {
            Place::Characters => core.refresh_label(true),
            Place::Sheet => core.refresh_label(false),
            Place::Server { .. } | Place::Login => None,
        };
        View {
            screen,
            busy,
            message: core.status_msg.clone(),
            saved_copy: saved_copy.map(str::to_string),
            wake: core.wake(),
            dice: self.dice.clone(),
            roll_log: self.roll_log.clone(),
            look: self.style.look.clone(),
            shelf: self.style.downloads.shelf(),
        }
    }
}
