//! Themes and new versions of the app, from the project's page on GitHub.
//!
//! The files there are part of one release. Two of them are lists, `app.json` and
//! `themes-<format>.json`, with the size and the SHA-256 of the files they name.
//! Android only installs an update that has the signature of the installed app.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use adventure_sheet_core::utils::storage;
use reqwest::{Client, Response};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::folder;
use crate::theme::{FORMAT, Theme};
use crate::worker::Command;

/// Where the files are. A build for tests can name another place.
const PLACE: &str = match option_env!("ADVENTURE_SHEET_DOWNLOADS") {
    Some(place) => place,
    None => "https://github.com/webstriiix/cli_adventure_sheet/releases/download/android",
};
const PATIENCE: Duration = Duration::from_secs(30);
/// More than any list or file here needs.
const MOST_BYTES: usize = 100 << 20;

/// A file, as a list describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct File {
    file: String,
    size: usize,
    sha256: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Release {
    version: String,
    #[serde(flatten)]
    file: File,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OfferedTheme {
    id: String,
    name: String,
    about: String,
    #[serde(flatten)]
    file: File,
}

#[derive(Deserialize)]
struct Catalog {
    themes: Vec<OfferedTheme>,
}

/// What a download in the background has to say.
#[derive(Debug)]
pub enum News {
    App(Result<Release, String>),
    /// How much of the update is there, in percent.
    AppPart(u8),
    AppFile(Result<PathBuf, String>),
    Themes(Result<Vec<OfferedTheme>, String>),
    ThemePart(String, u8),
    ThemeFile(String, Result<Vec<u8>, String>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Offered,
    /// In percent.
    Loading(u8),
    /// On the phone.
    Ready,
}

/// What the screens show of all this.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shelf {
    pub update: Option<Update>,
    pub themes: Vec<ThemeRow>,
    /// Why there are no more themes in the list.
    pub trouble: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub version: String,
    pub size: usize,
    pub step: Step,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThemeRow {
    pub id: String,
    pub name: String,
    pub about: String,
    pub size: usize,
    pub step: Step,
}

/// A theme on the phone, with the SHA-256 of its file.
struct Installed {
    theme: Arc<Theme>,
    sha256: String,
}

pub struct Downloads {
    rt: tokio::runtime::Handle,
    to_worker: Sender<Command>,
    http: Client,
    update: Option<(Release, Step)>,
    apk: Option<PathBuf>,
    installed: Vec<Installed>,
    offered: Vec<OfferedTheme>,
    loading: Vec<(String, u8)>,
    trouble: Option<String>,
}

impl Downloads {
    pub fn new(rt: tokio::runtime::Handle, to_worker: Sender<Command>) -> Self {
        let http = Client::builder()
            .connect_timeout(PATIENCE)
            .read_timeout(PATIENCE)
            .build()
            .unwrap_or_default();
        Self {
            rt,
            to_worker,
            http,
            update: None,
            apk: None,
            installed: installed(),
            offered: Vec::new(),
            loading: Vec::new(),
            trouble: None,
        }
    }

    pub fn theme(&self, id: &str) -> Option<Arc<Theme>> {
        let built_in = Theme::built_in();
        if built_in.id == id {
            return Some(built_in);
        }
        let found = self.installed.iter().find(|i| i.theme.id == id)?;
        Some(found.theme.clone())
    }

    pub fn shelf(&self) -> Shelf {
        let ready = |theme: &Theme| ThemeRow {
            id: theme.id.clone(),
            name: theme.name.clone(),
            about: theme.about.clone(),
            size: 0,
            step: Step::Ready,
        };
        let mut themes = vec![ready(&Theme::built_in())];
        themes.extend(self.installed.iter().map(|i| ready(&i.theme)));
        for offer in &self.offered {
            if self.theme(&offer.id).is_none() {
                let loading = self.loading.iter().find(|(id, _)| *id == offer.id);
                themes.push(ThemeRow {
                    id: offer.id.clone(),
                    name: offer.name.clone(),
                    about: offer.about.clone(),
                    size: offer.file.size,
                    step: loading.map_or(Step::Offered, |(_, part)| Step::Loading(*part)),
                });
            }
        }
        Shelf {
            update: self.update.as_ref().map(|(release, step)| Update {
                version: release.version.clone(),
                size: release.file.size,
                step: *step,
            }),
            themes,
            trouble: self.trouble.clone(),
        }
    }

    fn tell(&self) -> impl Fn(News) + Send + Sync + 'static {
        let to_worker = self.to_worker.clone();
        move |news| {
            // The worker only ends with the app.
            let _ = to_worker.send(Command::News(Box::new(news)));
        }
    }

    /// Ask whether there is something new.
    pub fn look(&mut self) {
        let (http, tell) = (self.http.clone(), self.tell());
        self.rt.spawn(async move {
            tell(News::App(list(&http, "app.json").await));
            let catalog = list::<Catalog>(&http, &format!("themes-{FORMAT}.json")).await;
            tell(News::Themes(catalog.map(|catalog| catalog.themes)));
        });
    }

    /// Download the update, or install the one that is there.
    pub fn update(&mut self) -> Result<(), String> {
        let tell = self.tell();
        let Some((release, step)) = &mut self.update else {
            return Ok(());
        };
        match step {
            Step::Loading(_) => {}
            Step::Ready => {
                let apk = self.apk.as_deref().ok_or("The update is gone.")?;
                folder::install(apk).map_err(|e| format!("Could not start the update: {e}"))?;
            }
            Step::Offered => {
                *step = Step::Loading(0);
                let (http, release) = (self.http.clone(), release.clone());
                self.rt.spawn(async move {
                    let content = fetch(&http, &release.file, |part| tell(News::AppPart(part)));
                    let kept = content.await.and_then(|apk| keep_apk(&release, &apk));
                    tell(News::AppFile(kept));
                });
            }
        }
        Ok(())
    }

    /// Download a theme, if there is one with this id that is not on its way.
    pub fn get_theme(&mut self, id: &str) {
        let Some(offer) = self.offered.iter().find(|offer| offer.id == id).cloned() else {
            return;
        };
        if self.loading.iter().any(|(loading, _)| loading == id) {
            return;
        }
        self.loading.push((offer.id.clone(), 0));
        let (http, tell) = (self.http.clone(), self.tell());
        self.rt.spawn(async move {
            let part = |part| tell(News::ThemePart(offer.id.clone(), part));
            let content = fetch(&http, &offer.file, part).await;
            tell(News::ThemeFile(offer.id, content));
        });
    }

    /// Note what a download said. Returns a theme that has just arrived.
    pub fn hear(&mut self, news: News) -> Result<Option<Arc<Theme>>, String> {
        match news {
            // Nobody asked for it, so that it failed is no news.
            News::App(Err(_)) => {}
            News::App(Ok(release)) => self.note_release(release),
            News::AppPart(part) => {
                if let Some((_, step)) = &mut self.update {
                    *step = Step::Loading(part);
                }
            }
            News::AppFile(file) => {
                let arrived = file.is_ok();
                if let Some((_, step)) = &mut self.update {
                    *step = if arrived { Step::Ready } else { Step::Offered };
                }
                self.apk = Some(file.map_err(|e| format!("Could not download the update: {e}"))?);
                self.update()?;
            }
            News::Themes(Err(problem)) => self.trouble = Some(problem),
            News::Themes(Ok(themes)) => {
                self.trouble = None;
                self.offered = themes;
                let old = self.offered.iter().filter(|offer| {
                    self.installed
                        .iter()
                        .any(|i| i.theme.id == offer.id && i.sha256 != offer.file.sha256)
                });
                for id in old.map(|offer| offer.id.clone()).collect::<Vec<_>>() {
                    self.get_theme(&id);
                }
            }
            News::ThemePart(id, part) => {
                if let Some(loading) = self.loading.iter_mut().find(|(i, _)| *i == id) {
                    loading.1 = part;
                }
            }
            News::ThemeFile(id, content) => {
                self.loading.retain(|(loading, _)| *loading != id);
                return content
                    .and_then(|content| self.install_theme(&id, &content))
                    .map(Some)
                    .map_err(|e| format!("Could not download the theme: {e}"));
            }
        }
        Ok(None)
    }

    fn note_release(&mut self, release: Release) {
        if matches!(self.update, Some((_, Step::Loading(_)))) {
            return;
        }
        self.update = None;
        self.apk = None;
        if !is_newer(&release.version, env!("CARGO_PKG_VERSION")) {
            // What an update left behind.
            if let Ok(folder) = folder::updates() {
                let _ = fs::remove_dir_all(folder);
            }
            return;
        }
        // Android may have closed the app before the update was installed.
        let apk = apk_path(&release).ok();
        self.apk = apk
            .filter(|apk| fs::read(apk).is_ok_and(|content| hash(&content) == release.file.sha256));
        let step = match self.apk {
            Some(_) => Step::Ready,
            None => Step::Offered,
        };
        self.update = Some((release, step));
    }

    fn install_theme(&mut self, id: &str, content: &[u8]) -> Result<Arc<Theme>, String> {
        let theme = Theme::unpack(content)?;
        let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if theme.id != id || !id.chars().all(safe) || id == Theme::built_in().id {
            return Err("it has a wrong name".into());
        }
        let folder = themes_folder().ok_or("there is no folder for it")?;
        fs::create_dir_all(&folder)
            .and_then(|()| fs::write(folder.join(format!("{id}.json")), content))
            .map_err(|e| e.to_string())?;
        let theme = Arc::new(theme);
        let new = Installed {
            theme: theme.clone(),
            sha256: hash(content),
        };
        match self.installed.iter_mut().find(|i| i.theme.id == id) {
            Some(old) => *old = new,
            None => self.installed.push(new),
        }
        Ok(theme)
    }
}

fn themes_folder() -> Option<PathBuf> {
    storage::own_folder("themes")
}

/// The themes on the phone. One that no longer fits the app is left out, and can be
/// downloaded again.
fn installed() -> Vec<Installed> {
    let files = themes_folder().and_then(|folder| fs::read_dir(folder).ok());
    let mut themes: Vec<_> = files
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let content = fs::read(file.ok()?.path()).ok()?;
            Some(Installed {
                theme: Arc::new(Theme::unpack(&content).ok()?),
                sha256: hash(&content),
            })
        })
        .collect();
    themes.sort_by(|a, b| a.theme.name.cmp(&b.theme.name));
    themes
}

fn apk_path(release: &Release) -> Result<PathBuf, String> {
    if !is_plain_name(&release.file.file) {
        return Err("it has a wrong name".into());
    }
    Ok(folder::updates()?.join(&release.file.file))
}

fn keep_apk(release: &Release, content: &[u8]) -> Result<PathBuf, String> {
    let path = apk_path(release)?;
    let folder = folder::updates()?;
    // Older updates only take up space.
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(&path, content))
        .map_err(|e| e.to_string())?;
    Ok(path)
}

fn is_plain_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    !name.starts_with('.') && name.chars().all(plain)
}

fn hash(content: &[u8]) -> String {
    let hash = Sha256::digest(content);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether version "0.2.0" comes after "0.1.9".
fn is_newer(version: &str, than: &str) -> bool {
    let numbers = |version: &str| -> Option<Vec<u32>> {
        version.split('.').map(|part| part.parse().ok()).collect()
    };
    numbers(version).is_some_and(|version| Some(version) > numbers(than))
}

async fn open(http: &Client, file: &str) -> Result<Response, String> {
    if !is_plain_name(file) {
        return Err("it has a wrong name".into());
    }
    let answer = http.get(format!("{PLACE}/{file}")).send().await;
    let answer = answer.map_err(|_| "GitHub could not be reached")?;
    if !answer.status().is_success() {
        return Err(format!("GitHub answered {}", answer.status()));
    }
    Ok(answer)
}

async fn list<T: for<'a> Deserialize<'a>>(http: &Client, file: &str) -> Result<T, String> {
    let content = read(open(http, file).await?, |_| {}).await?;
    serde_json::from_slice(&content).map_err(|_| "GitHub sent something else".into())
}

/// Download a file, and check that it is the one from the list.
async fn fetch(http: &Client, file: &File, part: impl Fn(u8)) -> Result<Vec<u8>, String> {
    let mut last = 0;
    let content = read(open(http, &file.file).await?, |bytes| {
        let now = (bytes * 100 / file.size.max(1)).min(100) as u8;
        if now != last {
            last = now;
            part(now);
        }
    });
    let content = content.await?;
    if hash(&content) != file.sha256 {
        return Err("the file arrived damaged. Try again".into());
    }
    Ok(content)
}

/// `so_far` gets the number of bytes that are there.
async fn read(mut answer: Response, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>, String> {
    let mut content = Vec::new();
    let broken = |_| "the connection was lost";
    while let Some(piece) = answer.chunk().await.map_err(broken)? {
        content.extend_from_slice(&piece);
        if content.len() > MOST_BYTES {
            return Err("it is too large".into());
        }
        so_far(content.len());
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as Program;
    use std::sync::mpsc::channel;

    fn downloads(rt: &tokio::runtime::Runtime) -> Downloads {
        adventure_sheet_core::test_env::ensure();
        Downloads::new(rt.handle().clone(), channel().0)
    }

    #[test]
    fn versions_are_compared_by_number() {
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.9", "0.1.9"));
        assert!(!is_newer("0.1.8", "0.1.9"));
        assert!(!is_newer("next", "0.1.9"));
    }

    #[test]
    fn names_stay_in_their_folder() {
        assert!(is_plain_name("adventure-sheet-0.1.7.apk"));
        assert!(!is_plain_name("../a"));
        assert!(!is_plain_name(".."));
    }

    #[test]
    fn packed_themes_can_be_installed() {
        let out = std::env::temp_dir().join(format!("themes-{}", std::process::id()));
        let packed = Program::new("python3")
            .arg("themes/pack.py")
            .arg(&out)
            .status();
        assert!(packed.unwrap().success());
        let catalog = fs::read(out.join(format!("themes-{FORMAT}.json"))).unwrap();
        let Catalog { themes } = serde_json::from_slice(&catalog).unwrap();
        assert!(!themes.is_empty());

        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut downloads = downloads(&rt);
        downloads.offered = themes.clone();
        for offer in &themes {
            let content = fs::read(out.join(&offer.file.file)).unwrap();
            assert_eq!(hash(&content), offer.file.sha256);
            assert_eq!(content.len(), offer.file.size);
            assert!(downloads.theme(&offer.id).is_none());
            let news = News::ThemeFile(offer.id.clone(), Ok(content.clone()));
            let theme = downloads.hear(news).unwrap().unwrap();
            assert_eq!((&theme.id, &theme.name), (&offer.id, &offer.name));
            // Under a name that is not its own, it could replace another theme.
            let news = News::ThemeFile("other".into(), Ok(content));
            assert!(downloads.hear(news).is_err());
        }
        // It is still there after a new start.
        let again = installed();
        assert_eq!(again.len(), themes.len());
        assert!(
            downloads
                .shelf()
                .themes
                .iter()
                .all(|t| t.step == Step::Ready)
        );
        let _ = fs::remove_dir_all(out);
    }

    #[test]
    fn only_a_newer_app_is_offered() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut downloads = downloads(&rt);
        let release = |version: &str| {
            serde_json::from_str(&format!(
                r#"{{"version":"{version}","file":"a.apk","size":3,"sha256":""}}"#
            ))
            .unwrap()
        };
        downloads.hear(News::App(Ok(release("99.0.0")))).unwrap();
        let update = downloads.shelf().update.unwrap();
        assert_eq!(
            (update.version.as_str(), update.step),
            ("99.0.0", Step::Offered)
        );
        downloads.hear(News::App(Ok(release("0.0.1")))).unwrap();
        assert_eq!(downloads.shelf().update, None);
    }
}
