use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}};

#[derive(Deserialize, Serialize)]
pub(crate) struct DeferredFile {
    pub(crate) message_id: u64,
    pub(crate) name: String,
    pub(crate) reason: String,
    pub(crate) updated_at: f64,
    #[serde(default)]
    pub(crate) retry_queued: bool,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct DeferredTopic {
    pub(crate) topic: String,
    pub(crate) files: BTreeMap<u64, DeferredFile>,
}

pub(crate) fn retry_dir(root: &Path, topic: &str) -> PathBuf {
    let key: String = topic.as_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
    root.join("mcp").join(".state").join("deferred-media").join(key)
}

pub(crate) fn deferred_topics(root: &Path) -> Vec<DeferredTopic> {
    let directory = root.join("mcp").join(".state").join("deferred-media");
    let Ok(entries) = fs::read_dir(directory) else { return Vec::new() };
    let mut topics: Vec<_> = entries.flatten().filter_map(|entry| {
        let path = entry.path();
        if path.extension()?.to_str()? != "json" {
            return None;
        }
        let mut topic: DeferredTopic = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
        let requests = retry_dir(root, &topic.topic);
        if path != requests.with_extension("json") || topic.files.is_empty() {
            return None;
        }
        for (id, file) in &mut topic.files {
            file.retry_queued = requests.join(id.to_string()).is_file();
        }
        Some(topic)
    }).collect();
    topics.sort_by(|left, right| left.topic.cmp(&right.topic));
    topics
}
