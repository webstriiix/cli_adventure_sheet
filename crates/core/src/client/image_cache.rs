use image::DynamicImage;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct ImageCache {
    #[allow(dead_code)] // reserved for future image rendering
    inner: Arc<RwLock<HashMap<String, DynamicImage>>>,
}

impl ImageCache {
    #[allow(dead_code)] // reserved for future image rendering
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    #[allow(dead_code)] // reserved for future image rendering
    pub fn get(&self, url: &str) -> Option<DynamicImage> {
        let read = self.inner.read().ok()?;
        read.get(url).cloned()
    }

    #[allow(dead_code)] // reserved for future image rendering
    pub fn insert(&self, url: String, image: DynamicImage) {
        if let Ok(mut write) = self.inner.write() {
            write.insert(url, image);
        }
    }

    #[allow(dead_code)] // reserved for future image rendering
    pub fn contains(&self, url: &str) -> bool {
        self.inner
            .read()
            .map(|r| r.contains_key(url))
            .unwrap_or(false)
    }
}
