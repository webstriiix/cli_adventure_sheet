//! Loads from the server while the saved copy is already on screen.
//!
//! A free server sleeps when nobody uses it and needs about a minute to wake
//! up, so the app never waits for it when there is a saved copy to show. Until
//! the server has answered, the copy can be old, and saving a change to it
//! could overwrite newer data. Keys that change something are therefore
//! refused for that time.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::Core;
use crate::client::trouble::Trouble;
use crate::client::{ApiClient, ApiError};
use crate::models::character::{
    Character, CharacterClass, CharacterClassResponse, CharacterHitDice, CharacterSpellSlot,
};
use crate::models::compendium::OptionalFeature;
use crate::utils::storage::{
    COMPENDIUM_CACHE_VERSION, CharacterListCache, CompendiumCache, FullCharacterCache,
};

pub const COMPENDIUM_FILE: &str = "compendium.json";
pub const LIST_FILE: &str = "characters.json";

/// How long a refresh may take. A sleeping server needs about a minute.
pub(crate) const REFRESH_TIMEOUT: Duration = Duration::from_secs(120);

/// The compendium is several megabytes and rarely changes, so a saved copy is
/// used this long before it is downloaded again.
const COMPENDIUM_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// After this long the server was probably asleep.
pub(crate) const SLOW_SERVER: Duration = Duration::from_secs(4);

pub const REFUSED: &str = "Still getting the latest data from the server. Try again in a moment.";

pub fn sheet_file(character_id: Uuid) -> String {
    format!("char_{character_id}.json")
}

/// Keep "Exhaustion" in a condition list exactly when the level is above 0.
pub(crate) fn sync_exhaustion_name(conditions: &mut Vec<String>, level: i32) {
    conditions.retain(|c| c != "Exhaustion");
    if level > 0 {
        conditions.push("Exhaustion".into());
    }
}

const REFUSED_OFFLINE: &str = "Not changed: this is a saved copy. Trying the server again.";

/// A request that runs while the app stays usable. Dropping it cancels it.
pub(crate) struct Job<T> {
    result: Receiver<Result<T, String>>,
    task: tokio::task::AbortHandle,
    started: Instant,
}

impl<T: Send + 'static> Job<T> {
    pub(crate) fn start(
        rt: &tokio::runtime::Handle,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> Self {
        Self::start_within(REFRESH_TIMEOUT, rt, work)
    }

    pub(crate) fn start_within(
        limit: Duration,
        rt: &tokio::runtime::Handle,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> Self {
        Self::start_unlimited(rt, async move {
            tokio::time::timeout(limit, work)
                .await
                .unwrap_or_else(|_| Err("the server did not answer".into()))
        })
    }

    /// Like `start_within`, but without a limit on the total time.
    pub(crate) fn start_unlimited(
        rt: &tokio::runtime::Handle,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> Self {
        let (tx, result) = channel();
        let task = rt.spawn(async move {
            let _ = tx.send(work.await);
        });
        Self {
            result,
            task: task.abort_handle(),
            started: Instant::now(),
        }
    }

    /// The result, once there is one.
    pub(crate) fn poll(&self) -> Option<Result<T, String>> {
        match self.result.try_recv() {
            Ok(done) => Some(done),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the request was interrupted".into())),
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The refreshes that are still running.
#[derive(Default)]
pub struct Refreshes {
    list: Option<Job<CharacterListCache>>,
    sheet: Option<(Uuid, Job<FullCharacterCache>)>,
    compendium: Option<Job<CompendiumCache>>,
    /// Waits for a server that sleeps.
    pub(crate) waking: Option<Job<()>>,
    /// Download the compendium again even if the saved copy is recent.
    compendium_wanted: bool,
}

/// What an app is showing, which decides what a finished refresh may touch.
#[derive(Debug, Clone, Copy, Default)]
pub struct Showing {
    pub character_list: bool,
    pub sheet: bool,
    /// Nothing on screen holds positions in the compendium lists.
    pub compendium_unused: bool,
}

/// What a refresh replaced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Refreshed {
    pub character_list: bool,
    /// The inventory, spells or feats of the open sheet have other rows now.
    pub sheet_rows: bool,
    /// The server that the player woke up answers now.
    pub awake: bool,
}

impl Core {
    // ── State ──────────────────────────────────────────────────────────────

    /// Whether anything is still loading, so the event loop must keep looking.
    pub fn refreshing(&self) -> bool {
        self.refreshes.list.is_some()
            || self.refreshes.sheet.is_some()
            || self.refreshes.compendium.is_some()
            || self.refreshes.waking.is_some()
            || self.reference.loading()
            || self.saving.is_some()
    }

    /// Whether the open sheet is a saved copy that the server has not confirmed.
    pub fn sheet_refreshing(&self) -> bool {
        let active = self.active_character.as_ref().map(|c| c.id);
        self.refreshes
            .sheet
            .as_ref()
            .is_some_and(|(id, _)| Some(*id) == active)
    }

    /// Says on the list or the sheet that what it shows may be out of date.
    pub fn refresh_label(&self, on_character_list: bool) -> Option<&'static str> {
        let started = match on_character_list {
            true => self.refreshes.list.as_ref().map(|job| job.started),
            _ if self.sheet_refreshing() => {
                self.refreshes.sheet.as_ref().map(|(_, job)| job.started)
            }
            _ => None,
        };
        match started {
            Some(started) if started.elapsed() > SLOW_SERVER => {
                Some("saved copy, waiting for the server to wake up")
            }
            Some(_) => Some("saved copy, updating"),
            None if self.refreshes.waking.is_some() => {
                Some("saved copy, waiting for the server to wake up")
            }
            None if self.client.trouble() == Some(Trouble::Asleep) => {
                Some("server asleep, saved copy")
            }
            None if self.client.trouble().is_some() => Some("server not running, saved copy"),
            None if self.is_offline => Some("offline, saved copy"),
            None => None,
        }
    }

    /// Refuse a change to the character list while it may be out of date.
    pub fn refuse_while_list_refreshes(&mut self) -> bool {
        let refuse = self.refreshes.list.is_some();
        if refuse {
            self.status_msg = REFUSED.into();
        }
        refuse
    }

    /// Whether the last answer of the server is missing, so that the sheet can
    /// be older than what the server has, and cannot be saved.
    pub fn sheet_unconfirmed(&self) -> bool {
        self.sheet_refreshing() || self.is_offline || self.client.trouble().is_some()
    }

    /// Refuse a change to the open sheet while it may be out of date. When
    /// there was no connection, this tries again to get one.
    pub fn refuse_while_sheet_refreshes(&mut self) -> bool {
        if self.sheet_refreshing() {
            self.status_msg = REFUSED.into();
            return true;
        }
        let refuse = self.sheet_unconfirmed();
        if refuse {
            self.refresh_sheet();
            self.status_msg = REFUSED_OFFLINE.into();
        }
        refuse
    }

    fn clear_refused_message(&mut self) {
        if [REFUSED, REFUSED_OFFLINE].contains(&self.status_msg.as_str()) {
            self.status_msg.clear();
        }
    }

    /// Forget running refreshes, whose results belong to an older state.
    pub fn cancel_refreshes(&mut self) {
        self.refreshes = Refreshes::default();
        self.reference.cancel();
    }

    pub fn cancel_list_refresh(&mut self) {
        self.refreshes.list = None;
    }

    pub fn cancel_sheet_refresh(&mut self) {
        self.refreshes.sheet = None;
    }

    // ── Start ──────────────────────────────────────────────────────────────

    /// Show the saved character list. `false` when there is none.
    pub fn show_saved_characters(&mut self) -> bool {
        // The file used to be a bare list of characters, without levels.
        let saved = self
            .storage
            .load_cache::<CharacterListCache>(LIST_FILE)
            .or_else(|| {
                let characters = self.storage.load_cache::<Vec<Character>>(LIST_FILE)?;
                Some(CharacterListCache {
                    characters,
                    levels: HashMap::new(),
                })
            });
        let Some(saved) = saved else { return false };
        self.set_characters(saved);
        true
    }

    /// Update the list in the background. Replaces a running update, which
    /// may have read the characters before the last change.
    pub fn refresh_characters(&mut self) {
        let client = self.client.clone();
        self.refreshes.list = Some(Job::start(&self.rt, async move {
            fetch_character_list(&client).await.map_err(describe)
        }));
    }

    /// Also download the compendium again, whatever its age.
    pub fn refresh_everything(&mut self) {
        self.refreshes.compendium_wanted = true;
        self.refresh_characters();
    }

    /// Use the saved compendium, or download it when there is none.
    pub fn load_compendium(&mut self) {
        match self.saved_compendium() {
            Some(saved) => self.set_compendium(saved),
            None => self.fetch_compendium_data(),
        }
    }

    pub fn saved_compendium(&self) -> Option<CompendiumCache> {
        self.storage
            .load_compendium_cache(COMPENDIUM_FILE, COMPENDIUM_CACHE_VERSION)
    }

    /// Runs after the list, because a small server is slow at doing both.
    fn refresh_compendium_if_due(&mut self) {
        let recent = self
            .storage
            .cache_age(COMPENDIUM_FILE)
            .is_some_and(|age| age < COMPENDIUM_MAX_AGE);
        let wanted = std::mem::take(&mut self.refreshes.compendium_wanted);
        if self.refreshes.compendium.is_some() || (recent && !wanted) {
            return;
        }
        let client = self.client.clone();
        let storage = self.storage.clone();
        let known_options = self.optional_features.clone();
        self.refreshes.compendium = Some(Job::start(&self.rt, async move {
            let compendium = fetch_compendium(&client, known_options)
                .await
                .map_err(|failed| failed.join(", "))?;
            storage.save_cache(COMPENDIUM_FILE, &compendium);
            Ok(compendium)
        }));
    }

    /// Open a character from the list: at once from the saved copy, which is
    /// then updated in the background, or from the server when there is none.
    /// Returns whether there is a sheet to show.
    pub fn open_character(&mut self, character_id: Uuid) -> bool {
        let saved = self
            .storage
            .load_cache::<FullCharacterCache>(&sheet_file(character_id));
        let Some(saved) = saved else {
            return self.load_character_sheet(character_id);
        };

        // Prompts wait for the server's data, which queues them again.
        let queued = self.level_up_queue.len();
        self.apply_character_data(saved.clone());
        self.level_up_queue.truncate(queued);
        self.is_offline = false;
        self.status_msg.clear();
        self.refresh_sheet_from(character_id, Some(saved));
        true
    }

    /// Update the open sheet in the background.
    pub fn refresh_sheet(&mut self) {
        if let Some(id) = self.active_character.as_ref().map(|c| c.id) {
            let saved = self.storage.load_cache(&sheet_file(id));
            self.refresh_sheet_from(id, saved);
        }
    }

    fn refresh_sheet_from(&mut self, character_id: Uuid, saved: Option<FullCharacterCache>) {
        let running = |(id, _): &(Uuid, _)| *id == character_id;
        if self.refreshes.sheet.as_ref().is_some_and(running) {
            return;
        }
        let client = self.client.clone();
        let classes = self.class_refs();
        let job = Job::start(&self.rt, async move {
            fetch_sheet(&client, character_id, &classes, saved)
                .await
                .map_err(describe)
        });
        self.refreshes.sheet = Some((character_id, job));
    }

    /// `(id, name, source)` of every class, to ask for class details.
    pub(crate) fn class_refs(&self) -> Vec<(i32, String, String)> {
        self.classes
            .iter()
            .map(|c| (c.id, c.name.clone(), c.source_slug.clone()))
            .collect()
    }

    // ── Finish ─────────────────────────────────────────────────────────────

    /// Take over what has arrived since the last call.
    pub fn poll_refreshes(&mut self, showing: Showing) -> Refreshed {
        self.poll_reference();
        let mut refreshed = Refreshed {
            awake: self.poll_waking(showing),
            ..Refreshed::default()
        };
        if let Some(done) = self.refreshes.list.as_ref().and_then(Job::poll) {
            self.refreshes.list = None;
            self.clear_refused_message();
            refreshed.character_list = done.is_ok();
            self.finish_list(done, showing);
        }

        let sheet = self.refreshes.sheet.as_ref();
        if let Some((id, done)) = sheet.and_then(|(id, job)| Some((*id, job.poll()?))) {
            self.refreshes.sheet = None;
            self.clear_refused_message();
            refreshed.sheet_rows = self.finish_sheet(id, done, showing);
        }

        if showing.compendium_unused
            && let Some(done) = self.refreshes.compendium.as_ref().and_then(Job::poll)
        {
            self.refreshes.compendium = None;
            match done {
                Ok(compendium) => self.set_compendium(compendium),
                Err(e) => tracing::warn!("Compendium not updated: {e}"),
            }
        }
        refreshed
    }

    fn finish_list(&mut self, done: Result<CharacterListCache, String>, showing: Showing) {
        match done {
            Ok(list) => {
                self.storage.save_cache(LIST_FILE, &list);
                self.set_characters(list);
                self.is_offline = false;
                self.cache_banner = None;
                self.refresh_compendium_if_due();
            }
            Err(e) => {
                self.is_offline = true;
                self.cache_banner = Some("Offline: data from cache".into());
                if showing.character_list {
                    self.status_msg = format!("Could not update the characters: {e}");
                }
            }
        }
    }

    /// Returns whether the rows of the lists on the sheet changed.
    fn finish_sheet(
        &mut self,
        id: Uuid,
        done: Result<FullCharacterCache, String>,
        showing: Showing,
    ) -> bool {
        let on_screen = showing.sheet && self.active_character.as_ref().map(|c| c.id) == Some(id);
        let mut sheet = match done {
            Ok(sheet) => sheet,
            Err(e) => {
                if on_screen {
                    self.is_offline = true;
                    self.status_msg = format!("Could not update this character: {e}");
                }
                return false;
            }
        };
        self.save_sheet(id, &mut sheet);
        if !on_screen {
            return false;
        }

        let hit_die = self.hit_die_selected;
        let rows = self.row_ids();
        self.apply_character_data(sheet);
        self.hit_die_selected = hit_die;
        self.is_offline = false;
        let changed = self.row_ids() != rows;
        self.send_unsent_notes();
        changed
    }

    /// What the rows of the inventory, spell and feat lists stand for.
    fn row_ids(&self) -> [Vec<i32>; 3] {
        [
            self.char_inventory.iter().map(|i| i.item_id).collect(),
            self.char_spells.iter().map(|s| s.spell_id).collect(),
            self.char_feats.iter().map(|f| f.feat_id).collect(),
        ]
    }

    /// Save a sheet from the server, with the spell sources only the app knows.
    pub(crate) fn save_sheet(&self, id: Uuid, sheet: &mut FullCharacterCache) {
        let file = sheet_file(id);
        if let Some(saved) = self.storage.load_cache::<FullCharacterCache>(&file) {
            sheet.spell_sources = saved.spell_sources;
        }
        self.storage.save_cache(&file, sheet);
    }

    pub(crate) fn set_characters(&mut self, list: CharacterListCache) {
        self.characters = list.characters;
        self.character_levels = list.levels;
    }

    pub(crate) fn set_compendium(&mut self, compendium: CompendiumCache) {
        self.classes = compendium.classes;
        self.races = compendium.races;
        self.backgrounds = compendium.backgrounds;
        self.all_spells = compendium.spells;
        self.all_items = compendium.items;
        self.all_feats = compendium.feats;
        self.optional_features = compendium.optional_features;
        self.subraces = compendium.subraces;
    }

    // ── Leave ──────────────────────────────────────────────────────────────

    /// Bring the saved copy up to date with the changes made on the sheet, so
    /// that opening it again does not show the old values first.
    pub fn save_open_sheet(&mut self) {
        // A copy the server has not confirmed has no changes to keep.
        if self.sheet_refreshing() {
            return;
        }
        let Some(character) = self.active_character.clone() else {
            return;
        };
        let id = character.id;
        let file = sheet_file(id);
        let Some(mut saved) = self.storage.load_cache::<FullCharacterCache>(&file) else {
            return;
        };
        if let Some(listed) = self.characters.iter_mut().find(|c| c.id == id) {
            *listed = character.clone();
        }

        saved.character = character;
        saved.feats = self.char_feats.clone();
        saved.spells = self.char_spells.clone();
        saved.inventory = self.char_inventory.clone();
        saved.proficiencies = self.char_proficiencies.clone();
        saved.weapon_masteries = self.char_weapon_masteries.clone();
        saved.spellcasting_slots = self.char_spellcasting_slots.clone();
        saved.spell_slots = (1..)
            .zip(self.spell_slots_used)
            .map(|(slot_level, used)| CharacterSpellSlot {
                character_id: id,
                slot_level,
                expended: used.into(),
            })
            .collect();
        saved.hit_dice = [6, 8, 10, 12]
            .into_iter()
            .filter_map(|die_size| {
                let used = self.hit_dice_used[crate::hit_die_index(die_size)?];
                Some(CharacterHitDice {
                    character_id: id,
                    die_size,
                    expended: used.into(),
                })
            })
            .collect();
        saved.resource_pools = self.resource_pools.clone();
        saved.conditions = self.conditions.clone();
        saved.conditions_on_server = self.conditions_on_server;
        saved.exhaustion = self.exhaustion;
        saved.exhaustion_on_server = self.exhaustion_on_server;
        saved.concentration = self.concentrating_on;
        saved.concentration_on_server = self.concentration_on_server;
        if let (Some(actions), Some(now)) = (&mut saved.actions, &self.char_actions) {
            for action in &mut actions.limited_use {
                if let Some(now) = now.limited_use.iter().find(|a| a.name == action.name) {
                    action.current_uses = now.current_uses;
                }
            }
        }
        self.storage.save_cache(&file, &saved);
    }

    /// Wait for the running refreshes, for drivers that look at the screen
    /// right after a key press.
    #[cfg(any(test, feature = "test-support", feature = "headless"))]
    pub fn wait_for_refreshes(&mut self, showing: Showing) -> Refreshed {
        let mut refreshed = Refreshed::default();
        let started = Instant::now();
        while self.refreshing() && started.elapsed() < Duration::from_secs(20) {
            let done = self.poll_refreshes(showing);
            refreshed.character_list |= done.character_list;
            refreshed.sheet_rows |= done.sheet_rows;
            refreshed.awake |= done.awake;
            std::thread::sleep(Duration::from_millis(2));
        }
        refreshed
    }
}

fn describe(error: ApiError) -> String {
    match error {
        ApiError::Api { status: 401, .. } => {
            "the login has expired. Log out with L in the character list and log in again.".into()
        }
        ApiError::Request(e) if e.is_connect() || e.is_timeout() => {
            "the server cannot be reached.".into()
        }
        ApiError::Unavailable(trouble) => format!("{trouble}."),
        other => other.to_string(),
    }
}

// ── Requests ───────────────────────────────────────────────────────────────

/// How many class-level requests may run at once while filling the list.
const LEVEL_CONCURRENCY: usize = 4;

/// The characters with their levels, which the character list does not carry.
pub(crate) async fn fetch_character_list(
    client: &ApiClient,
) -> Result<CharacterListCache, ApiError> {
    let characters = client.get_characters().await?;
    let levels = fetch_character_levels(client, &characters).await;
    Ok(CharacterListCache { characters, levels })
}

/// Total level of each character, from `GET /characters/{id}/classes`.
///
/// The requests run concurrently but bounded, so a long character list does
/// not open one connection per character. A character whose classes cannot be
/// read stays out of the map: its level is unknown, and the list says "Lvl ?"
/// instead of showing a wrong level.
async fn fetch_character_levels(
    client: &ApiClient,
    characters: &[Character],
) -> HashMap<Uuid, i32> {
    let permits = std::sync::Arc::new(tokio::sync::Semaphore::new(LEVEL_CONCURRENCY));
    let mut requests = tokio::task::JoinSet::new();
    for character in characters {
        let client = client.clone();
        let permits = permits.clone();
        let id = character.id;
        requests.spawn(async move {
            let _permit = permits.acquire_owned().await;
            (id, client.get_character_classes(id).await.ok())
        });
    }

    let mut levels = HashMap::new();
    while let Some(joined) = requests.join_next().await {
        let Ok((id, Some(classes))) = joined else {
            continue;
        };
        let class_levels: Vec<i32> = classes.iter().map(|c| c.level).collect();
        if let Some(total) = crate::models::total_level_from_class_responses(&class_levels) {
            levels.insert(id, total);
        }
    }
    levels
}

/// The whole compendium, or the names of the parts that failed. Invocations
/// and metamagic are not essential: `known_options` stands in for them.
pub(crate) async fn fetch_compendium(
    client: &ApiClient,
    known_options: Vec<OptionalFeature>,
) -> Result<CompendiumCache, Vec<&'static str>> {
    let (classes, races, backgrounds, spells, items, feats, subraces, invocations, metamagic) = tokio::join!(
        client.get_classes(None, None),
        client.get_races(None, None),
        client.get_backgrounds(None, None),
        client.get_spells(None, None),
        client.get_items(None, None),
        client.get_compendium_feats(None),
        client.get_subraces(),
        client.get_optional_features("EI"),
        client.get_optional_features("MM"),
    );
    let optional_features = match (invocations, metamagic) {
        (Err(_), Err(_)) => known_options,
        (invocations, metamagic) => invocations
            .into_iter()
            .chain(metamagic)
            .flatten()
            .filter(|f| !f.source_slug.is_empty())
            .collect(),
    };

    match (classes, races, backgrounds, spells, items, feats, subraces) {
        (
            Ok(classes),
            Ok(races),
            Ok(backgrounds),
            Ok(spells),
            Ok(items),
            Ok(feats),
            Ok(subraces),
        ) => Ok(CompendiumCache {
            version: COMPENDIUM_CACHE_VERSION,
            classes,
            races,
            backgrounds,
            spells,
            items,
            feats,
            subraces,
            optional_features,
        }),
        failed => Err([
            ("classes", failed.0.is_err()),
            ("races", failed.1.is_err()),
            ("backgrounds", failed.2.is_err()),
            ("spells", failed.3.is_err()),
            ("items", failed.4.is_err()),
            ("feats", failed.5.is_err()),
            ("subraces", failed.6.is_err()),
        ]
        .into_iter()
        .filter_map(|(name, bad)| bad.then_some(name))
        .collect()),
    }
}

/// Everything the sheet shows. A part that cannot be read keeps its value
/// from `saved`, so one failed request does not empty a tab or the saved copy.
pub(crate) async fn fetch_sheet(
    client: &ApiClient,
    id: Uuid,
    classes: &[(i32, String, String)],
    saved: Option<FullCharacterCache>,
) -> Result<FullCharacterCache, ApiError> {
    let (
        character,
        class_list,
        sheet,
        feats,
        spells,
        inventory,
        spell_slots,
        hit_dice,
        actions,
        proficiencies,
        lineage,
        spellcasting_slots,
        masteries,
        optional_features,
        resource_pools,
        conditions,
        concentration,
    ) = tokio::join!(
        client.get_character(id),
        client.get_character_classes(id),
        client.get_character_sheet(id),
        client.get_feats(id),
        client.get_character_spells(id),
        client.get_inventory(id),
        client.get_spell_slots(id),
        client.get_hit_dice(id),
        client.get_character_actions(id),
        client.get_proficiencies(id),
        client.get_character_race_lineage(id),
        client.get_spellcasting_slots(id),
        client.get_weapon_masteries(id),
        client.get_character_optional_features(id),
        client.get_resource_pools(id),
        client.get_conditions(id),
        client.get_concentration(id),
    );
    let character = character?;
    let saved = saved.unwrap_or_default();

    // 404 means an older server that does not keep conditions: the saved list
    // is the only one there is. Another failure keeps what was saved. The
    // Exhaustion level is the server's when it sends one; otherwise the saved one.
    let fallback = saved.kept_exhaustion();
    let (conditions, conditions_on_server, exhaustion, exhaustion_on_server) = match conditions {
        Ok(answer) => {
            // Without the level, the server's list says whether Exhaustion is on.
            let level = match answer.exhaustion {
                Some(level) => level,
                None if answer.conditions.iter().any(|c| c == "Exhaustion") => {
                    saved.exhaustion.max(1)
                }
                None => 0,
            };
            (answer.conditions, true, level, answer.exhaustion.is_some())
        }
        Err(ApiError::Api { status: 404, .. }) => {
            (saved.conditions.clone(), false, fallback, false)
        }
        Err(_) => (
            saved.conditions.clone(),
            saved.conditions_on_server,
            fallback,
            saved.exhaustion_on_server,
        ),
    };
    let mut conditions = conditions;
    sync_exhaustion_name(&mut conditions, exhaustion);
    // The same rule for concentration: 404 is an older server, not a stop.
    let (concentration, concentration_on_server) = match concentration {
        Ok(spell) => (spell, true),
        Err(ApiError::Api { status: 404, .. }) => (saved.concentration, false),
        Err(_) => (saved.concentration, saved.concentration_on_server),
    };

    // The sheet response carries the authoritative total level and
    // proficiency bonus; XP says nothing about the real level.
    let (total_level, proficiency_bonus, spellcasting) = match sheet {
        Ok(sheet) => (
            Some(sheet.total_level()),
            Some(sheet.proficiency_bonus),
            sheet.spellcasting,
        ),
        Err(_) => (
            saved.total_level,
            saved.proficiency_bonus,
            saved.spellcasting,
        ),
    };
    let level = total_level
        .unwrap_or_else(|| crate::models::rules::level_from_xp(character.experience_pts));

    // Class details can only be asked for by name.
    let class_list = class_list.ok().filter(|list| !list.is_empty());
    let class_id = character.class_id.unwrap_or(1);
    let (class_name, class_source) = class_ref(class_id, class_list.as_deref(), classes)
        .unwrap_or_else(|| ("Unknown".into(), "PHB".into()));
    let char_classes = match &class_list {
        Some(list) => list.iter().map(|c| owned_class(id, c)).collect(),
        None if !saved.char_classes.is_empty() => saved.char_classes,
        None => vec![CharacterClass {
            id: 0,
            character_id: id,
            class_id: character.class_id.unwrap_or(0),
            level,
            is_primary: true,
            subclass_id: None,
        }],
    };
    let subclass_name = match &class_list {
        Some(list) => list
            .iter()
            .find(|c| c.is_primary)
            .and_then(|c| c.subclass_name.clone())
            .unwrap_or_default(),
        None => saved.subclass_name,
    };
    let extra_classes: Vec<_> = char_classes
        .iter()
        .filter(|c| !c.is_primary)
        .filter_map(|c| {
            Some((
                c.class_id,
                class_ref(c.class_id, class_list.as_deref(), classes)?,
            ))
        })
        .collect();

    // Class resources follow the level of the primary class, not the total.
    let class_level = char_classes
        .iter()
        .find(|c| c.is_primary)
        .map_or(level, |c| c.level);
    let (class_detail, resources, extra_class_details) = tokio::join!(
        client.get_class_detail(&class_name, &class_source),
        client.get_class_resources(&class_name, &class_source, class_level),
        async {
            let mut details = Vec::new();
            for (class_id, (name, source)) in &extra_classes {
                let known = || {
                    let mut known = saved.extra_class_details.iter();
                    known.find(|d| d.class.id == *class_id).cloned()
                };
                let detail = client.get_class_detail(name, source).await.ok();
                details.extend(detail.or_else(known));
            }
            details
        },
    );

    Ok(FullCharacterCache {
        character,
        feats: feats.unwrap_or(saved.feats),
        spells: spells.unwrap_or(saved.spells),
        inventory: inventory.unwrap_or(saved.inventory),
        spell_slots: spell_slots.unwrap_or(saved.spell_slots),
        hit_dice: hit_dice.unwrap_or(saved.hit_dice),
        proficiencies: proficiencies.unwrap_or(saved.proficiencies),
        class_detail: class_detail
            .ok()
            .or(saved.class_detail.filter(|d| d.class.id == class_id)),
        actions: actions.ok().or(saved.actions),
        resources: resources.ok().or(saved
            .resources
            .filter(|r| r.class_name == class_name && r.level == class_level)),
        spell_sources: saved.spell_sources,
        subclass_name,
        char_classes,
        char_race_lineage: lineage.unwrap_or(saved.char_race_lineage),
        total_level,
        proficiency_bonus,
        extra_class_details,
        spellcasting,
        // 404 means an older server that does not keep these counters.
        resource_pools: match resource_pools {
            Ok(pools) => Some(pools),
            Err(ApiError::Api { status: 404, .. }) => None,
            Err(_) => saved.resource_pools,
        },
        conditions,
        conditions_on_server,
        exhaustion,
        exhaustion_on_server,
        concentration,
        concentration_on_server,
        spellcasting_slots: spellcasting_slots.ok().or(saved.spellcasting_slots),
        weapon_masteries: match masteries {
            Ok(masteries) => masteries
                .iter()
                .filter_map(|m| m.get("mastery_name").and_then(|v| v.as_str()))
                .map(str::to_string)
                .collect(),
            Err(_) => saved.weapon_masteries,
        },
        optional_features: optional_features.unwrap_or(saved.optional_features),
    })
}

/// Name and source of a class: from the character, or else the compendium.
fn class_ref(
    class_id: i32,
    character_classes: Option<&[CharacterClassResponse]>,
    compendium: &[(i32, String, String)],
) -> Option<(String, String)> {
    let own = character_classes
        .unwrap_or_default()
        .iter()
        .find(|c| c.class_id == class_id)
        .map(|c| (c.class_name.clone(), c.class_source.clone()));
    own.or_else(|| {
        let (_, name, source) = compendium.iter().find(|(id, ..)| *id == class_id)?;
        Some((name.clone(), source.clone()))
    })
}

fn owned_class(character_id: Uuid, class: &CharacterClassResponse) -> CharacterClass {
    CharacterClass {
        id: 0,
        character_id,
        class_id: class.class_id,
        level: class.level,
        is_primary: class.is_primary,
        subclass_id: class.subclass_id,
    }
}
