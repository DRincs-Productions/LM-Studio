use std::{
    collections::{BTreeMap, VecDeque},
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use serde::{Deserialize, Serialize};

const CHANNEL: &str = "Patatina VIP Forum";
const DOWNLOAD_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_DELAY: Duration = Duration::from_secs(10 * 60);
const STATE_FILE: &str = "topic-archive-state.json";
const REPORT_FILE: &str = "topic_download_report.json";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    last_input_signature: Option<String>,
    last_scan_at: Option<u64>,
    scan_signature: Option<String>,
    pending_reviews: VecDeque<String>,
    pending_downloads: VecDeque<String>,
    current_download: Option<String>,
    retry_after: Option<u64>,
    download_failed: bool,
    #[serde(default)]
    deferred_reviews: BTreeMap<String, u64>,
}

#[derive(Debug)]
enum Phase {
    CookieImport,
    Download { topic: String, signature: String },
    Review { topic: String, output_path: PathBuf },
}

/// Schedules topic downloads below foreground jobs and OneTrainer, then asks OpenCode to review each topic.
pub(crate) struct Scheduler {
    root: PathBuf,
    state: State,
    child: Option<Child>,
    phase: Option<Phase>,
    startup_cookie_import_pending: bool,
    overlap: Option<(Child, String)>,
    overlap_failed: Option<String>,
}

impl Scheduler {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            root: configured_root(),
            state: read_state(data_dir),
            child: None,
            phase: None,
            startup_cookie_import_pending: true,
            overlap: None,
            overlap_failed: None,
        }
    }

    /// Returns true while a low-priority child is running or has just started.
    pub(crate) fn tick(&mut self, data_dir: &Path, idle: bool) -> io::Result<bool> {
        self.set_fingerprint_pause(!idle)?;
        if !idle {
            self.stop_overlap()?;
            return self.stop_child(data_dir, "Preempted by higher-priority work");
        }

        self.poll_overlap(data_dir)?;
        if let Some(child) = self.child.as_mut() {
            let Some(status) = child.try_wait()? else {
                if matches!(self.phase, Some(Phase::Review { .. })) {
                    self.start_overlap(data_dir)?;
                }
                return Ok(true);
            };
            self.child = None;
            let phase = self.phase.take();
            match phase {
                Some(Phase::CookieImport) => {
                    self.startup_cookie_import_pending = false;
                    if status.success() {
                        log(data_dir, "Startup social cookie import completed");
                    } else {
                        log(data_dir, &format!(
                            "Startup social cookie import exited with {status}; topic downloads remain available"
                        ));
                    }
                    return Ok(false);
                }
                Some(Phase::Download { topic, signature }) => {
                    self.state.scan_signature = Some(signature);
                    self.state.download_failed = !status.success();
                    let reported = match report_topics(&self.root) {
                        Ok(topics) => topics,
                        Err(error) => {
                            self.state.retry_after = Some(now_seconds().saturating_add(RETRY_DELAY.as_secs()));
                            save_state(data_dir, &self.state)?;
                            log(data_dir, &format!("Could not read topic download report: {error}"));
                            return Ok(false);
                        }
                    };
                    if reported.is_empty() && !status.success() {
                        self.state.download_failed = false;
                        self.state.retry_after = Some(now_seconds().saturating_add(RETRY_DELAY.as_secs()));
                        save_state(data_dir, &self.state)?;
                        log(data_dir, &format!(
                            "Topic download pass failed with {status}; retrying after the idle backoff"
                        ));
                        return Ok(false);
                    }
                    let topic_outcome = reported.iter().find(|(reported_topic, _)| reported_topic == &topic);
                    if let Some((_, outcome)) = topic_outcome {
                        self.state.pending_reviews.push_back(topic.clone());
                        if outcome != "completed" {
                            self.state.download_failed = true;
                        }
                    } else if status.success() {
                        self.state.current_download = None;
                    }
                    self.state.retry_after = None;
                    if self.state.pending_reviews.is_empty() {
                        if self.state.current_download.is_none() {
                            self.finish_topic(data_dir)?;
                        } else {
                            self.state.retry_after = Some(now_seconds().saturating_add(RETRY_DELAY.as_secs()));
                        }
                        save_state(data_dir, &self.state)?;
                        log(data_dir, &format!(
                            "Topic download pass ended with {}; no topic needs duplicate review",
                            status
                        ));
                        return Ok(false);
                    }
                    save_state(data_dir, &self.state)?;
                    log(data_dir, &format!(
                        "Topic download pass ended with {}; queued {} topic review(s)",
                        status,
                        self.state.pending_reviews.len()
                    ));
                    return self.start_next_review(data_dir);
                }
                Some(Phase::Review { topic, output_path }) => {
                    let output = fs::read_to_string(&output_path).unwrap_or_default();
                    let outcome = persisted_review_result(&self.review_report(&topic), &topic);
                    let deferred = outcome.as_ref().is_some_and(|value| {
                        value["review_disposition"].as_str() == Some("deferred_media_errors")
                            && value["coverage_complete"].as_bool() == Some(false)
                    });
                    let completed = status.success() && has_completion_marker(&output, &topic)
                        && outcome.as_ref().is_some_and(verified_review_result);
                    {
                        if self.state.pending_reviews.front() == Some(&topic) {
                            self.state.pending_reviews.pop_front();
                        }
                        self.state.retry_after = None;
                        if !self.state.download_failed {
                            self.state.current_download = None;
                        }
                        save_state(data_dir, &self.state)?;
                        if !completed {
                            self.state.deferred_reviews.insert(topic.clone(), now_seconds());
                            log(data_dir, &format!("Review deferred for '{topic}' (media errors: {deferred}, process {status}); continuing queue"));
                        } else {
                            self.state.deferred_reviews.remove(&topic);
                            log(data_dir, &format!("OpenCode duplicate review completed for topic '{topic}'"));
                        }
                        save_state(data_dir, &self.state)?;
                        if self.state.pending_reviews.is_empty() {
                            if self.overlap.is_some() {
                                return Ok(true);
                            }
                            return self.finish_topic(data_dir);
                        }
                        return self.start_next_review(data_dir);
                    }

                }
                None => return Ok(false),
            }
        }

        if self.startup_cookie_import_pending {
            return self.start_cookie_import(data_dir);
        }

        if !self.state.pending_reviews.is_empty() {
            self.start_overlap(data_dir)?;
            if self.state.retry_after.is_some_and(|time| now_seconds() < time) {
                return Ok(false);
            }
            return self.start_next_review(data_dir);
        }

        if self.overlap.is_some() {
            return Ok(true);
        }

        if self.state.current_download.is_some() {
            if self.state.retry_after.is_some_and(|time| now_seconds() < time) {
                return Ok(false);
            }
            let topic = self.state.current_download.clone().expect("checked above");
            return self.start_download(data_dir, topic, self.state.scan_signature.clone().unwrap_or_default());
        }

        if let Some(topic) = self.state.pending_downloads.pop_front() {
            self.state.current_download = Some(topic.clone());
            self.state.scan_signature = self.state.scan_signature.clone().or(self.state.last_input_signature.clone());
            save_state(data_dir, &self.state)?;
            return self.start_download(data_dir, topic, self.state.scan_signature.clone().unwrap_or_default());
        }

        if self.state.retry_after.is_some_and(|time| now_seconds() < time) {
            return Ok(false);
        }

        if !self.root.is_dir() {
            return Ok(false);
        }
        let signature = input_signature(&self.root)?;
        let changed = self.state.last_input_signature.as_deref() != Some(&signature);
        let interval_due = self.state.last_scan_at.is_none_or(|last| {
            now_seconds().saturating_sub(last) >= DOWNLOAD_INTERVAL.as_secs()
        });
        if !changed && !interval_due {
            return Ok(false);
        }
        let topics = local_topic_names(&self.root)?;
        self.state.pending_downloads = topics.into();
        self.state.scan_signature = Some(signature.clone());
        save_state(data_dir, &self.state)?;
        if let Some(topic) = self.state.pending_downloads.pop_front() {
            self.state.current_download = Some(topic.clone());
            save_state(data_dir, &self.state)?;
            return self.start_download(data_dir, topic, signature);
        }
        self.finish_scan();
        save_state(data_dir, &self.state)?;
        Ok(false)
    }

    fn set_fingerprint_pause(&self, paused: bool) -> io::Result<()> {
        let directory = self.root.join("mcp").join(".state");
        if !directory.is_dir() {
            return Ok(());
        }
        let path = directory.join("fingerprint-gpu.paused");
        if paused && !path.exists() {
            fs::File::create(path)?;
        } else if !paused && path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    pub(crate) fn stop(&mut self, data_dir: &Path) -> io::Result<()> {
        self.set_fingerprint_pause(true)?;
        self.stop_overlap()?;
        if self.stop_child(data_dir, "Coordinator is stopping")? {
            return Err(io::Error::other("Low-priority topic process is still running"));
        }
        Ok(())
    }

    fn overlap_report(&self, topic: &str) -> PathBuf {
        let key = topic.as_bytes().iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        self.root.join("mcp").join(".state").join(format!("topic-overlap-{key}.json"))
    }

    fn start_overlap(&mut self, data_dir: &Path) -> io::Result<()> {
        let session = self.root.join("telegram_download.session");
        if self.overlap.is_some() || !session.is_file() {
            return Ok(());
        }
        let Some(topic) = self.state.pending_downloads.front().cloned() else {
            return Ok(());
        };
        if self.overlap_failed.as_ref() == Some(&topic)
            || self.state.pending_reviews.contains(&topic)
            || self.state.current_download.as_ref() == Some(&topic)
        {
            return Ok(());
        }
        let report = self.overlap_report(&topic);
        if report.exists() {
            fs::remove_file(&report)?;
        }
        let mut command = Command::new(configured_python(&self.root));
        command.current_dir(&self.root)
            .env("PYTHONUTF8", "1")
            .args(["main.py", "download-topic-folders", "--channel", CHANNEL,
                   "--topic", &topic, "--output", "downloads", "--keep-social-links",
                   "--parallel-download", "--session", "telegram_download", "--report-file"])
            .arg(report)
            .stdin(Stdio::null());
        match spawn_logged(command, data_dir) {
            Ok(child) => {
                log(data_dir, &format!("Started parallel download for topic '{topic}'"));
                self.overlap = Some((child, topic));
            }
            Err(error) => {
                self.overlap_failed = Some(topic.clone());
                log(data_dir, &format!("Parallel download unavailable for '{topic}': {error}"));
            }
        }
        Ok(())
    }

    fn poll_overlap(&mut self, data_dir: &Path) -> io::Result<()> {
        let Some((child, _)) = self.overlap.as_mut() else { return Ok(()) };
        let Some(status) = child.try_wait()? else { return Ok(()) };
        let (_, topic) = self.overlap.take().expect("parallel download exists");
        let report = self.overlap_report(&topic);
        let completed = report_topics_at(&report).is_ok_and(|items| items.iter()
            .any(|(name, result)| name == &topic && result == "completed"));
        if status.success() && completed {
            self.state.pending_downloads.retain(|name| name != &topic);
            if !self.state.pending_reviews.contains(&topic) {
                self.state.pending_reviews.push_back(topic.clone());
            }
            save_state(data_dir, &self.state)?;
            log(data_dir, &format!("Parallel download finished for '{topic}'; review queued"));
        } else {
            self.overlap_failed = Some(topic.clone());
            log(data_dir, &format!("Parallel download failed for '{topic}'; kept in regular queue"));
        }
        Ok(())
    }

    fn stop_overlap(&mut self) -> io::Result<()> {
        if let Some((child, _)) = self.overlap.as_mut() {
            if child.try_wait()?.is_none() {
                child.kill()?;
                child.wait()?;
            }
        }
        self.overlap = None;
        Ok(())
    }

    fn start_download(&mut self, data_dir: &Path, topic: String, signature: String) -> io::Result<bool> {
        let python = configured_python(&self.root);
        let report = self.root.join("mcp").join(".state").join(REPORT_FILE);
        if report.exists() {
            fs::remove_file(&report)?;
        }
        let args = [
            "main.py",
            "download-topic-folders",
            "--channel",
            CHANNEL,
            "--topic",
            &topic,
            "--output",
            "downloads",
            "--report-file",
        ];
        let mut command = Command::new(python);
        command
            .current_dir(&self.root)
            .env("PYTHONUTF8", "1")
            .args(args)
            .arg(report)
            .stdin(Stdio::null());
        match spawn_logged(command, data_dir) {
            Ok(child) => {
                self.child = Some(child);
                self.phase = Some(Phase::Download { topic: topic.clone(), signature });
                self.state.download_failed = false;
                log(data_dir, &format!("Started idle download for topic '{topic}'"));
                Ok(true)
            }
            Err(error) => {
                self.state.retry_after = Some(now_seconds().saturating_add(RETRY_DELAY.as_secs()));
                save_state(data_dir, &self.state)?;
                log(data_dir, &format!("Could not start topic download process: {error}"));
                Ok(false)
            }
        }
    }

    fn start_cookie_import(&mut self, data_dir: &Path) -> io::Result<bool> {
        self.startup_cookie_import_pending = false;
        let cookie_file = self.root.join("cookies.txt");
        if !cookie_file.is_file() {
            log(data_dir, "Startup social cookie import skipped: root cookies.txt is missing");
            return Ok(false);
        }
        let mut command = Command::new(configured_python(&self.root));
        command
            .current_dir(&self.root)
            .env("PYTHONUTF8", "1")
            .args(["main.py", "social-login", "--platform", "all", "--cookie-file"])
            .arg(cookie_file)
            .stdin(Stdio::null());
        match spawn_logged(command, data_dir) {
            Ok(child) => {
                self.child = Some(child);
                self.phase = Some(Phase::CookieImport);
                log(data_dir, "Started startup social cookie import from root cookies.txt");
                Ok(true)
            }
            Err(error) => {
                log(data_dir, &format!("Could not start startup social cookie import: {error}"));
                Ok(false)
            }
        }
    }

    fn review_report(&self, topic: &str) -> PathBuf {
        let regular = self.root.join("mcp").join(".state").join(REPORT_FILE);
        if report_topics_at(&regular).is_ok_and(|items| items.iter().any(|(name, _)| name == topic)) {
            regular
        } else {
            self.overlap_report(topic)
        }
    }

    fn start_next_review(&mut self, data_dir: &Path) -> io::Result<bool> {
        let Some(topic) = self.state.pending_reviews.front().cloned() else {
            return Ok(false);
        };
        let report = self.review_report(&topic);
        let prompt = format!(
            "Review duplicate media for exactly one recently downloaded Telegram topic: {topic:?}.\n\n\
             Read the attached AGENTS.md and follow its complete numbered-video and duplicate-review procedure.\n\
             If a topic report is attached, use it to identify the download pass. Use the existing topic-archive MCP tools and the exact topic name above.\n\
             First recover with jobs() and inspect any existing work for this topic; do not start a concurrent or duplicate review job.\n\
             Wait for active jobs to finish, including long silent inspections. Run inspect, examine every numbered video and base with media_preview, repair only verified inferior duplicate copies as AGENTS.md allows, then integrate and run the AI duplicate review. When numbered copies are unreadable but the base decodes completely, use repair_upload with source, family_ids from inspection and evidence for one family at a time as described in AGENTS.md. Require byte identity or an exact prefix for every copy. Check job_status for confirmed replacement and deletions before continuing. Preserve unresolved unreadable files and record them in the numbered review note; continue reviewing readable candidates. For a verified unreadable Telegram video, use repair_upload with source, target, message_id and evidence before review. Only use an alternate source when full equivalence is supported. Coverage errors defer final sync and leave the topic eligible for a later pass.\n\
             The default search uses persistent perceptual and temporal fingerprints; PyTorch and OpenCLIP are optional. Read job_status.progress and coverage errors.\n\
             For every candidate pair, preview both files including endpoints and matched intervals. Use media_preview compare_name for full decoded evidence when needed. Decide one removal at a time under AGENTS.md; keep different or uncertain content and extra footage. Supply remove_message_id from the pending entry for remote deletion.\n\
             Read all warnings and final sync counts. Do not update Wrangler or GOVD secrets, do not download another topic, do not use shell, and do not reveal cookies.\n\
             Print the exact final marker TOPIC_REVIEW_COMPLETE: {topic} only after the full required workflow and final sync have succeeded. If anything is blocked or failed, report it and omit the marker."
        );
        let mut command = Command::new(
            env::var_os("OPENCODE_EXECUTABLE").unwrap_or_else(|| "opencode".into()),
        );
        command
            // OpenCode loads the project MCP configuration from the workspace root.
            .current_dir(&self.root)
            .args([
                "run",
                "--model",
                "openai/gpt-6-luna",
                "--file",
            ])
            .arg(self.root.join("AGENTS.md"));
        if report.is_file() {
            command.arg("--file").arg(report);
        }
        command
            .args(["--title", "Review downloaded topic duplicates", "--auto"])
            .arg(prompt)
            .stdin(Stdio::null());
        let config = self.root.join("opencode.json");
        if config.is_file() && env::var_os("OPENCODE_CONFIG").is_none() {
            command.env("OPENCODE_CONFIG", config);
        }
        let output_path = review_output_path(data_dir, &topic);
        match spawn_to_path(command, &output_path) {
            Ok(child) => {
                self.child = Some(child);
                self.phase = Some(Phase::Review { topic: topic.clone(), output_path });
                log(data_dir, &format!("Started OpenCode duplicate review for topic '{topic}'"));
                Ok(true)
            }
            Err(error) => {
                self.state.retry_after = Some(now_seconds().saturating_add(RETRY_DELAY.as_secs()));
                save_state(data_dir, &self.state)?;
                log(data_dir, &format!("Could not start OpenCode duplicate review: {error}"));
                Ok(false)
            }
        }
    }

    fn stop_child(&mut self, data_dir: &Path, reason: &str) -> io::Result<bool> {
        let Some(child) = self.child.as_mut() else {
            return Ok(false);
        };
        let already_exited = child.try_wait()?.is_some();
        if !already_exited {
            if let Err(error) = child.kill() {
                if child.try_wait()?.is_none() {
                    log(data_dir, &format!("Could not stop low-priority child: {error}"));
                    return Ok(true);
                }
            } else if let Err(error) = child.wait() {
                log(data_dir, &format!("Could not confirm low-priority child exit: {error}"));
                return Ok(true);
            }
        }
        self.child.take();
        if matches!(&self.phase, Some(Phase::CookieImport)) {
            self.startup_cookie_import_pending = true;
        }
        self.phase = None;
        log(data_dir, reason);
        Ok(false)
    }

    fn finish_scan(&mut self) {
        if self.state.download_failed {
            self.state.scan_signature = None;
            self.state.last_scan_at = None;
            self.state.retry_after = Some(now_seconds().saturating_add(RETRY_DELAY.as_secs()));
            self.state.download_failed = false;
            return;
        }
        self.state.last_input_signature = self.state.scan_signature.take();
        self.state.last_scan_at = Some(now_seconds());
        self.state.retry_after = None;
    }

    fn finish_topic(&mut self, data_dir: &Path) -> io::Result<bool> {
        if self.state.download_failed {
            self.state.retry_after = Some(now_seconds().saturating_add(RETRY_DELAY.as_secs()));
            self.state.download_failed = false;
        } else {
            self.state.retry_after = None;
        }
        if self.state.current_download.is_some() {
            if self.state.retry_after.is_some() {
                save_state(data_dir, &self.state)?;
                return Ok(false);
            }
            let topic = self.state.current_download.clone().expect("checked above");
            save_state(data_dir, &self.state)?;
            return self.start_download(data_dir, topic, self.state.scan_signature.clone().unwrap_or_default());
        }
        if let Some(topic) = self.state.pending_downloads.pop_front() {
            self.state.current_download = Some(topic.clone());
            save_state(data_dir, &self.state)?;
            return self.start_download(data_dir, topic, self.state.scan_signature.clone().unwrap_or_default());
        }
        self.finish_scan();
        save_state(data_dir, &self.state)?;
        Ok(false)
    }
}

fn configured_root() -> PathBuf {
    env::var_os("SHADOW_TOPIC_ARCHIVE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\py-cli"))
}

fn configured_python(root: &Path) -> PathBuf {
    env::var_os("SHADOW_TOPIC_ARCHIVE_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            #[cfg(windows)]
            {
                root.join(".venv").join("Scripts").join("python.exe")
            }
            #[cfg(not(windows))]
            {
                root.join(".venv").join("bin").join("python")
            }
        })
}

fn input_signature(root: &Path) -> io::Result<String> {
    let mut names = Vec::new();
    let topic_root = root.join("downloads").join(CHANNEL);
    if topic_root.is_dir() {
        for entry in fs::read_dir(topic_root)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && !entry.file_name().to_string_lossy().starts_with('.') {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.sort();
    let queue = root.join("topic_queue.txt");
    let queue_text = fs::read_to_string(queue).unwrap_or_default();
    Ok(format!("{}\n{}", names.join("\n"), queue_text))
}

fn local_topic_names(root: &Path) -> io::Result<Vec<String>> {
    let topic_root = root.join("downloads").join(CHANNEL);
    let mut names = Vec::new();
    if topic_root.is_dir() {
        for entry in fs::read_dir(topic_root)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && !entry.file_name().to_string_lossy().starts_with('.') {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.sort();
    Ok(names)
}

fn report_topics(root: &Path) -> io::Result<Vec<(String, String)>> {
    let path = root.join("mcp").join(".state").join(REPORT_FILE);
    report_topics_at(&path)
}

fn report_topics_at(path: &Path) -> io::Result<Vec<(String, String)>> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let value: serde_json::Value = serde_json::from_str(&contents).map_err(io_other)?;
    let Some(entries) = value.get("topics").and_then(serde_json::Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut topics = Vec::new();
    for entry in entries {
        if let Some(topic) = entry.get("topic").and_then(serde_json::Value::as_str) {
            if !topic.trim().is_empty() && !topics.iter().any(|(known, _): &(String, String)| known == topic) {
                let outcome = entry.get("outcome").and_then(serde_json::Value::as_str).unwrap_or("failed");
                topics.push((topic.to_string(), outcome.to_string()));
            }
        }
    }
    Ok(topics)
}

fn spawn_logged(mut command: Command, data_dir: &Path) -> io::Result<Child> {
    fs::create_dir_all(data_dir)?;
    let log_path = data_dir.join("topic-archive.log");
    let output = fs::OpenOptions::new().create(true).append(true).open(log_path)?;
    command
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::from(output));
    hide_console(&mut command);
    command.spawn()
}

fn spawn_to_path(mut command: Command, path: &Path) -> io::Result<Child> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let output = fs::File::create(path)?;
    command
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::from(output));
    hide_console(&mut command);
    command.spawn()
}

fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);

    #[cfg(not(windows))]
    let _ = command;
}

fn review_output_path(data_dir: &Path, topic: &str) -> PathBuf {
    let slug: String = topic
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { '_' })
        .take(48)
        .collect();
    data_dir.join(format!("topic-review-{}-{slug}.log", now_seconds()))
}

fn persisted_review_result(report: &Path, topic: &str) -> Option<serde_json::Value> {
    let download_report = fs::read(report).ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let Some(started) = download_report.as_ref()
        .and_then(|value| value["created_at"].as_f64()) else {
        return None;
    };
    let Some(state_dir) = report.parent() else { return None };
    let Ok(records) = fs::read_dir(state_dir.join("jobs")) else {
        return None;
    };
    let mut latest = None;
    for entry in records.flatten() {
        let path = entry.path();
        let status = fs::read(path.join("status.json")).ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        let Some(status) = status else { continue };
        if status["topic"].as_str() != Some(topic)
            || status["operation"].as_str() != Some("review") {
            continue;
        }
        let updated = status["updated_at"].as_f64().unwrap_or(0.0);
        if latest.as_ref().is_none_or(|(time, _, _)| updated > *time) {
            latest = Some((updated, status, path));
        }
    }
    let Some((updated, status, path)) = latest else { return None };
    if updated < started || status["state"].as_str() != Some("completed") {
        return None;
    }
    let result = fs::read(path.join("result.json")).ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    result
}

fn verified_review_result(value: &serde_json::Value) -> bool {
    value["review_complete"].as_bool() == Some(true)
        && value["coverage_complete"].as_bool() == Some(true)
        && value["final_sync_failed"].as_u64() == Some(0)
        && value["final_sync_uploaded"].as_u64().is_some()
}

fn has_completion_marker(output: &str, topic: &str) -> bool {
    let expected = format!("TOPIC_REVIEW_COMPLETE: {topic}");
    output.lines().any(|line| line.trim() == expected)
}

fn read_state(data_dir: &Path) -> State {
    fs::read(data_dir.join(STATE_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_state(data_dir: &Path, state: &State) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let path = data_dir.join(STATE_FILE);
    let temp = data_dir.join(format!("{STATE_FILE}.tmp"));
    fs::write(&temp, serde_json::to_vec_pretty(state).map_err(io_other)?)?;
    fs::rename(temp, path)
}

fn log(data_dir: &Path, message: &str) {
    if let Ok(mut output) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_dir.join("coordinator.log"))
    {
        let _ = writeln!(output, "{:?} [topic archive] {message}", SystemTime::now());
    }
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn io_other(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::Other, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::has_completion_marker;

    #[test]
    fn completion_marker_must_be_an_exact_line() {
        assert!(has_completion_marker(
            "Review finished.\nTOPIC_REVIEW_COMPLETE: Bianchetta Lacusta\n",
            "Bianchetta Lacusta"
        ));
        assert!(!has_completion_marker(
            "TOPIC_REVIEW_COMPLETE: Bianchetta Lacusta non stampato.",
            "Bianchetta Lacusta"
        ));
        assert!(!has_completion_marker(
            "TOPIC_REVIEW_COMPLETE: Bianchetta Lacusta altre note",
            "Bianchetta Lacusta"
        ));
        assert!(!has_completion_marker(
            "TOPIC_REVIEW_COMPLETE: Bianchetta Lacusta\n",
            "Another topic"
        ));
    }
}
