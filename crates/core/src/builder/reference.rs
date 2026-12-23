//! Class details, lineages and decision points for the builder.
//!
//! They come from the server, but they are rules and not part of a character,
//! so they are asked for once and kept. Without this the builder would wait
//! for the server on almost every key.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::Core;
use crate::client::{ApiClient, ApiError};
use crate::models::character::{
    ClassLevelInput, DecisionPoint, DecisionStatus, ProgressionPreviewRequest,
    ProgressionPreviewResponse,
};
use crate::models::{ClassDetailResponse, RaceLineage};
use crate::refresh::{COMPENDIUM_FILE, Job};

pub const REFERENCE_FILE: &str = "builder_reference.json";

/// Bump when the saved shapes change.
const REFERENCE_VERSION: u32 = 1;

const MAX_LEVEL: i32 = super::state::MAX_STANDARD_TOTAL_LEVEL;

/// How many requests may run at once while filling the saved copy.
const CONCURRENCY: usize = 4;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ReferenceData {
    version: u32,
    class_details: Vec<ClassDetailResponse>,
    /// By race id.
    lineages: BTreeMap<i32, Vec<RaceLineage>>,
    class_points: Vec<ClassPoints>,
}

/// The decision points of a class at every level, with one subclass or none.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClassPoints {
    class_name: String,
    source_slug: String,
    subclass_short_name: Option<String>,
    points: Vec<DecisionPoint>,
}

impl ReferenceData {
    fn class_detail(&self, name: &str, source: &str) -> Option<&ClassDetailResponse> {
        self.class_details
            .iter()
            .find(|d| d.class.name == name && d.class.source_slug == source)
    }

    fn put_class_detail(&mut self, detail: ClassDetailResponse) {
        self.class_details.retain(|d| {
            d.class.name != detail.class.name || d.class.source_slug != detail.class.source_slug
        });
        self.class_details.push(detail);
    }

    fn points(&self, class: &ClassLevelInput) -> Option<Vec<DecisionPoint>> {
        let known = self.class_points.iter().find(|p| p.is_for(class))?;
        Some(at_level(&known.points, class.level))
    }

    fn put_points(&mut self, class: &ClassLevelInput, points: Vec<DecisionPoint>) {
        self.class_points.retain(|p| !p.is_for(class));
        self.class_points.push(ClassPoints {
            class_name: class.class_name.clone(),
            source_slug: class.source_slug.clone(),
            subclass_short_name: class.subclass_short_name.clone(),
            points,
        });
    }
}

impl ClassPoints {
    fn is_for(&self, class: &ClassLevelInput) -> bool {
        self.class_name == class.class_name
            && self.source_slug == class.source_slug
            && self.subclass_short_name == class.subclass_short_name
    }
}

/// The points of a class as the server's preview gives them for `level`: it
/// always lists every level, and only the status depends on the level.
fn at_level(points: &[DecisionPoint], level: i32) -> Vec<DecisionPoint> {
    let mut points = points.to_vec();
    for point in &mut points {
        point.status = if point.level > level {
            DecisionStatus::Locked
        } else if point.required_count <= 0 {
            DecisionStatus::Complete
        } else {
            DecisionStatus::Pending
        };
    }
    points
}

#[derive(Default)]
pub(crate) struct Reference {
    data: Arc<Mutex<ReferenceData>>,
    loaded: bool,
    /// Fetches everything the builder is likely to ask for.
    all: Option<Job<ReferenceData>>,
    /// Fetches the class the player is looking at.
    viewed: Option<Job<ClassDetailResponse>>,
}

impl Reference {
    fn data(&self) -> MutexGuard<'_, ReferenceData> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn loading(&self) -> bool {
        self.all.is_some() || self.viewed.is_some()
    }

    pub(crate) fn cancel(&mut self) {
        self.all = None;
        self.viewed = None;
    }
}

impl Core {
    /// Get the rules that the builder needs, in the background: the saved copy
    /// at once, and new ones if the compendium was downloaded after it.
    pub fn prepare_builder(&mut self) {
        if !self.reference.loaded {
            self.reference.loaded = true;
            if let Some(saved) = self.storage.load_cache::<ReferenceData>(REFERENCE_FILE)
                && saved.version == REFERENCE_VERSION
            {
                *self.reference.data() = saved;
            }
        }
        if self.reference.all.is_some() || self.classes.is_empty() || self.reference_is_recent() {
            return;
        }

        // Both lists start with this filter on. The rest is fetched if needed.
        let classes = self
            .classes
            .iter()
            .filter(|c| !super::class::hidden_by_xphb_filter(&self.classes, c))
            .map(|c| (c.name.clone(), c.source_slug.clone()))
            .collect();
        let races = self
            .races
            .iter()
            .filter(|r| r.source_slug.eq_ignore_ascii_case("XPHB"))
            .map(|r| r.id)
            .collect();
        let client = self.client.clone();
        let storage = self.storage.clone();
        let data = self.reference.data.clone();
        self.reference.all = Some(Job::start(&self.rt, async move {
            let fetched = fetch_all(client, classes, races, data).await?;
            storage.save_cache(REFERENCE_FILE, &fetched);
            Ok(fetched)
        }));
    }

    fn reference_is_recent(&self) -> bool {
        if self.reference.data().version != REFERENCE_VERSION {
            return false;
        }
        let age = |file| self.storage.cache_age(file);
        match (age(REFERENCE_FILE), age(COMPENDIUM_FILE)) {
            (Some(reference), Some(compendium)) => reference <= compendium,
            _ => false,
        }
    }

    /// Take over what the background requests have brought.
    pub(crate) fn poll_reference(&mut self) {
        if let Some(done) = self.reference.all.as_ref().and_then(Job::poll) {
            self.reference.all = None;
            match done {
                Ok(fetched) => *self.reference.data() = fetched,
                Err(e) => tracing::warn!("Builder rules not updated: {e}"),
            }
        }
        if let Some(done) = self.reference.viewed.as_ref().and_then(Job::poll) {
            self.reference.viewed = None;
            match done {
                Ok(detail) => self.reference.data().put_class_detail(detail),
                Err(e) => tracing::warn!("Class not loaded: {e}"),
            }
        }
    }

    /// Put a class in `class_detail` if that takes no waiting. Returns whether
    /// it is there now.
    pub fn show_known_class(&mut self, class_id: i32) -> bool {
        if self.class_detail.as_ref().map(|d| d.class.id) == Some(class_id) {
            return true;
        }
        let known = self.class_name_and_source(class_id).and_then(|(n, s)| {
            let data = self.reference.data();
            data.class_detail(&n, &s)
                .filter(|d| d.class.id == class_id)
                .cloned()
        });
        let found = known.is_some();
        if found {
            self.class_detail = known;
        }
        found
    }

    /// Put a class in `class_detail`, now or once the server has sent it.
    pub fn view_class(&mut self, class_id: i32) {
        // Only the class on screen now is worth a request.
        self.reference.viewed = None;
        if self.show_known_class(class_id) {
            return;
        }
        let Some((name, source)) = self.class_name_and_source(class_id) else {
            return;
        };
        let client = self.client.clone();
        self.reference.viewed = Some(Job::start(&self.rt, async move {
            client
                .get_class_detail(&name, &source)
                .await
                .map_err(|e| e.to_string())
        }));
    }

    fn class_name_and_source(&self, class_id: i32) -> Option<(String, String)> {
        let class = self.classes.iter().find(|c| c.id == class_id)?;
        Some((class.name.clone(), class.source_slug.clone()))
    }

    /// A class with its features and subclasses. Waits for the server the
    /// first time.
    pub(crate) fn class_detail_of(
        &self,
        class_id: i32,
        name: &str,
        source: &str,
    ) -> Result<ClassDetailResponse, ApiError> {
        let known = self.reference.data().class_detail(name, source).cloned();
        if let Some(known) = known.filter(|d| d.class.id == class_id) {
            return Ok(known);
        }
        let detail = self
            .rt
            .block_on(self.client.get_class_detail(name, source))?;
        self.reference.data().put_class_detail(detail.clone());
        Ok(detail)
    }

    /// The lineages of a species. Waits for the server the first time.
    pub(crate) fn lineages_of(&self, race_id: i32) -> Result<Vec<RaceLineage>, ApiError> {
        let known = self.reference.data().lineages.get(&race_id).cloned();
        if let Some(known) = known {
            return Ok(known);
        }
        let lineages = self.rt.block_on(self.client.get_race_lineages(race_id))?;
        self.reference
            .data()
            .lineages
            .insert(race_id, lineages.clone());
        Ok(lineages)
    }

    /// The decision points of a new character with these classes. Waits for
    /// the server the first time a class and subclass are asked for.
    pub(crate) fn preview_progression(
        &self,
        request: &ProgressionPreviewRequest,
    ) -> Result<ProgressionPreviewResponse, ApiError> {
        let mut decision_points = Vec::new();
        for class in &request.classes {
            let known = self.reference.data().points(class);
            decision_points.extend(match known {
                Some(points) => points,
                None => {
                    let points = self.rt.block_on(fetch_points(&self.client, class))?;
                    self.reference.data().put_points(class, points.clone());
                    at_level(&points, class.level)
                }
            });
        }
        Ok(ProgressionPreviewResponse {
            total_level: request.classes.iter().map(|c| c.level).sum(),
            decision_points,
        })
    }
}

async fn fetch_points(
    client: &ApiClient,
    class: &ClassLevelInput,
) -> Result<Vec<DecisionPoint>, ApiError> {
    let class = ClassLevelInput {
        level: MAX_LEVEL,
        ..class.clone()
    };
    let request = ProgressionPreviewRequest {
        classes: vec![class],
    };
    Ok(client.preview_progression(&request).await?.decision_points)
}

/// Fetch the rules of these classes and species. Each part also goes into
/// `shared` when it arrives, so the builder can use it before the rest is in.
async fn fetch_all(
    client: ApiClient,
    classes: Vec<(String, String)>,
    races: Vec<i32>,
    shared: Arc<Mutex<ReferenceData>>,
) -> Result<ReferenceData, String> {
    type Put = Box<dyn Fn(&mut ReferenceData) + Send>;
    let permits = Arc::new(Semaphore::new(CONCURRENCY));
    let mut requests: JoinSet<Result<Put, ApiError>> = JoinSet::new();

    fn limited<F: Future<Output = Result<Put, ApiError>> + Send + 'static>(
        requests: &mut JoinSet<Result<Put, ApiError>>,
        permits: &Arc<Semaphore>,
        request: F,
    ) {
        let permits = permits.clone();
        requests.spawn(async move {
            let _permit = permits.acquire_owned().await;
            request.await
        });
    }

    for (name, source) in classes {
        let class = ClassLevelInput {
            class_name: name.clone(),
            source_slug: source.clone(),
            level: MAX_LEVEL,
            subclass_short_name: None,
        };
        let detail_client = client.clone();
        limited(&mut requests, &permits, async move {
            let detail = detail_client.get_class_detail(&name, &source).await?;
            Ok(Box::new(move |d: &mut ReferenceData| d.put_class_detail(detail.clone())) as Put)
        });
        let points_client = client.clone();
        limited(&mut requests, &permits, async move {
            let points = fetch_points(&points_client, &class).await?;
            Ok(Box::new(move |d: &mut ReferenceData| d.put_points(&class, points.clone())) as Put)
        });
    }
    for race_id in races {
        let client = client.clone();
        limited(&mut requests, &permits, async move {
            let lineages = client.get_race_lineages(race_id).await?;
            Ok(Box::new(move |d: &mut ReferenceData| {
                d.lineages.insert(race_id, lineages.clone());
            }) as Put)
        });
    }

    let mut fetched = ReferenceData {
        version: REFERENCE_VERSION,
        ..Default::default()
    };
    while let Some(done) = requests.join_next().await {
        let put = done
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        put(&mut fetched);
        put(&mut shared.lock().unwrap_or_else(|e| e.into_inner()));
    }
    Ok(fetched)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(level: i32, required_count: i32) -> DecisionPoint {
        DecisionPoint {
            name: String::new(),
            level,
            choice_type: "skill".into(),
            required_count,
            current_choices: Vec::new(),
            status: DecisionStatus::Pending,
            grant_key: None,
            class_name: None,
            source_slug: None,
            subclass_short_name: None,
            options: None,
        }
    }

    #[test]
    fn only_the_status_of_a_point_depends_on_the_level() {
        let points = [point(1, 1), point(3, 0), point(4, 2)];
        let status =
            |level| -> Vec<_> { at_level(&points, level).iter().map(|p| p.status).collect() };
        use DecisionStatus::{Complete, Locked, Pending};
        assert_eq!(status(1), [Pending, Locked, Locked]);
        assert_eq!(status(3), [Pending, Complete, Locked]);
        assert_eq!(status(20), [Pending, Complete, Pending]);
    }
}
