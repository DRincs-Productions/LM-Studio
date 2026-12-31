use std::{env, collections::BTreeMap, fs::{self, File}, io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}};
use tauri::Manager;

#[path = "../../coordinator/src/deferred_media.rs"]
mod deferred_media;
use deferred_media::{DeferredTopic, deferred_topics, retry_dir};

#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct TopicQueue {
    current_download: Option<String>,
    pending_downloads: Vec<String>,
    pending_reviews: Vec<String>,
    deferred_reviews: BTreeMap<String, u64>,
    retry_after: Option<u64>,
    #[serde(skip_deserializing)]
    activity: Option<&'static str>,
    #[serde(skip_deserializing)]
    progress: Option<DownloadProgress>,
    #[serde(skip_deserializing)]
    review: Option<serde_json::Value>,
    #[serde(skip_deserializing)]
    deferred_media: Vec<DeferredTopic>,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct DownloadProgress {
    message_id: u64,
    name: String,
    received: u64,
    total: Option<u64>,
    updated_at: f64,
}

fn archive_root() -> PathBuf {
    env::var_os("SHADOW_TOPIC_ARCHIVE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\py-cli"))
}

fn download_progress(root: &Path, topic: &str) -> Option<DownloadProgress> {
    let name: String = topic.as_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
    let path = root.join("mcp").join(".state").join(format!("topic-progress-{name}.json"));
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn recent_activity(path: &Path) -> io::Result<Option<&'static str>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(32 * 1024)))?;
    let mut bytes = Vec::new();
    file.take(32 * 1024).read_to_end(&mut bytes)?;
    let log = String::from_utf8_lossy(&bytes);
    Ok(log.lines().rev().find_map(|line| {
        if line.contains("Queue dispatch paused") {
            return Some("paused");
        }
        let (_, message) = line.split_once("[topic archive] ")?;
        if message.starts_with("Started controller duplicate review") || message.starts_with("Started OpenCode duplicate review") {
            Some("review")
        } else if message.starts_with("Started idle download") {
            Some("download")
        } else if message.starts_with("Started startup social cookie import") {
            Some("preparing")
        } else if message.starts_with("Preempted") {
            Some("paused")
        } else if message.starts_with("controller duplicate review") || message.starts_with("OpenCode duplicate review")
            || message.starts_with("Review deferred")
            || message.starts_with("Startup social cookie import completed")
            || message.starts_with("Coordinator is stopping")
        {
            Some("waiting")
        } else {
            None
        }
    }))
}

#[tauri::command]
pub fn get_topic_queue(app: tauri::AppHandle) -> Result<TopicQueue, String> {
    let dir = app.path().app_data_dir().map_err(|error| error.to_string())?;
    let root = archive_root();
    let state = match fs::read(dir.join("topic-archive-state.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string())?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => TopicQueue::default(),
        Err(error) => return Err(error.to_string()),
    };
    Ok(TopicQueue {
        review: fs::read(dir.join("review-progress.json")).ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok()),
        progress: state.current_download.as_deref().and_then(|topic| download_progress(&root, topic)),
        deferred_media: deferred_topics(&root),
        activity: recent_activity(&dir.join("coordinator.log")).ok().flatten(),
        ..state
    })
}

#[tauri::command]
pub fn retry_topic_media(topic: String, message_id: u64) -> Result<(), String> {
    let root = archive_root();
    if !deferred_topics(&root).iter().any(|entry| entry.topic == topic && entry.files.contains_key(&message_id)) {
        return Err("This Telegram attachment is no longer deferred.".to_string());
    }
    let directory = retry_dir(&root, &topic);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    match File::create_new(directory.join(message_id.to_string())) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}
