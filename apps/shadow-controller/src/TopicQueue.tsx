import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type QueueSnapshot = {
  review?: { topic: string; phase: string; model: string; pid: number; updated: number; reason?: string;
    current?: number; total?: number; name?: string; evidence: string } | null;
  current_download: string | null;
  pending_downloads: string[];
  pending_reviews: string[];
  deferred_reviews: Record<string, number>;
  deferred_media: { topic: string; files: Record<string, {
    message_id: number; name: string; reason: string; updated_at: number; retry_queued: boolean;
  }> }[];
  retry_after: number | null;
  progress: { message_id: number; name: string; received: number; total: number | null; updated_at: number } | null;
  activity: "download" | "review" | "preparing" | "paused" | "waiting" | null;
};

type Workload = {
  training: { id: string; name: string; state: string; detail: string | null; paused: boolean }[];
  generation: {
    id: string; operation: string; state: string; engine: string | null;
    created_at: string; started_at: string | null; error_code: string | null;
  }[];
};

const fileSize = (bytes: number) => new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(bytes / 1048576) + " MiB";

const dateTime = (seconds: number) => new Date(seconds * 1000).toLocaleString();

export function TopicQueue({ coordinatorRunning }: { coordinatorRunning: boolean }) {
  const [snapshot, setSnapshot] = useState<QueueSnapshot | null>(null);
  const [error, setError] = useState(false);
  const [workload, setWorkload] = useState<Workload | null>(null);
  const [workloadError, setWorkloadError] = useState(false);

  useEffect(() => {
    let mounted = true;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      const [queue, work] = await Promise.allSettled([
        invoke<QueueSnapshot>("get_topic_queue"),
        invoke<Workload>("get_workload_snapshot"),
      ]);
      if (!mounted) return;
      if (queue.status === "fulfilled") setSnapshot(queue.value);
      if (work.status === "fulfilled") setWorkload(work.value);
      setError(queue.status === "rejected");
      setWorkloadError(work.status === "rejected");
      timer = setTimeout(refresh, 3000);
    }
    void refresh();
    return () => {
      mounted = false;
      clearTimeout(timer);
    };
  }, []);

  return (
    <div className="topic-queue">
      <WorkloadPanels workload={workload} error={workloadError} />
      {snapshot
        ? <TopicPanels queue={snapshot} error={error} coordinatorRunning={coordinatorRunning} />
        : <p role="status">{error ? "Topic queue unavailable. Retrying…" : "Loading topic queue…"}</p>}
    </div>
  );
}

function TopicPanels({ queue, error, coordinatorRunning }: {
  queue: QueueSnapshot; error: boolean; coordinatorRunning: boolean;
}) {
  const [submitting, setSubmitting] = useState<string | null>(null);
  const [retryError, setRetryError] = useState<string | null>(null);
  async function retry(topic: string, messageId: number) {
    setSubmitting(`${topic}:${messageId}`);
    setRetryError(null);
    try {
      await invoke("retry_topic_media", { topic, messageId });
    } catch (error) {
      setRetryError(String(error));
    } finally {
      setSubmitting(null);
    }
  }
  const activity = coordinatorRunning ? queue.activity : null;
  const reviewing = activity === "review" && queue.pending_reviews.length > 0;
  const downloading = activity === "download" && !!queue.current_download;
  const retrying = queue.retry_after !== null && queue.retry_after * 1000 > Date.now();
  const status = !coordinatorRunning ? "Coordinator offline"
    : retrying ? "Waiting to retry"
    : activity === "paused" ? "Paused for higher priority work"
    : activity === "preparing" ? "Preparing social sessions"
    : reviewing ? "Reviewing duplicates"
    : downloading ? "Downloading from Telegram"
    : "Waiting for work";
  const activeTopic = reviewing ? queue.pending_reviews[0] : queue.current_download;
  const review = queue.review;
  const age = review ? Math.max(0, Math.floor(Date.now() / 1000 - review.updated)) : 0;
  const live = reviewing && review?.topic === activeTopic;
  const deferred = Object.entries(queue.deferred_reviews).sort((a, b) => b[1] - a[1]);

  return (
    <div className="topic-queue">
      <section className="topic-queue-panel" aria-label="Current topic activity">
        <div className="eyebrow">TOPIC ARCHIVE</div>
        <h2>{status}</h2>
        {activeTopic && <p>{activeTopic}</p>}
        {review && (live || review.reason) && <div className="topic-transfer" role="status">
          <strong>{live ? "Review" : "Last review"} · {review.topic} · {review.phase}</strong>
          <small>{review.model} · PID {review.pid} · Updated {dateTime(review.updated)}</small>
          {review.name && <small>{review.name}</small>}
          {review.total && review.current != null ? <><small>{review.current} / {review.total}</small>
            <progress aria-label="Review progress" value={review.current} max={review.total} /></> : null}
          {review.reason ? <strong>Blocked · {review.reason}</strong> :
            live && age > 180 && <strong>No progress for {age} s · Check worker log</strong>}
          <small style={{overflowWrap:"anywhere"}}>Evidence · {review.evidence}</small>
        </div>}
        {queue.progress && <div className="topic-transfer">
          <strong>{queue.progress.name}</strong>
          <small>{fileSize(queue.progress.received)}
            {queue.progress.total ? " / " + fileSize(queue.progress.total) : ""}
            {" · Updated " + dateTime(queue.progress.updated_at)}
          </small>
          {queue.progress.total !== null && queue.progress.total > 0 &&
            <progress
              aria-label="Telegram file transfer"
              value={Math.min(queue.progress.received, queue.progress.total)}
              max={queue.progress.total}
            />}
        </div>}
        {retrying && queue.retry_after && <p>Retry after {dateTime(queue.retry_after)}</p>}
        {error && <p role="status">Refresh failed. Showing the last available snapshot.</p>}
      </section>
      <div className="topic-queue-columns">
        <QueueList title="Waiting for download" topics={queue.pending_downloads} />
        <QueueList title="Waiting for duplicate review" topics={reviewing ? queue.pending_reviews.slice(1) : queue.pending_reviews} />
      </div>
      <section className="topic-queue-panel">
        <h2>Deferred reviews ({deferred.length})</h2>
        {deferred.length ? <ul>{deferred.map(([topic, time]) => <li key={topic}>{topic}<small>{dateTime(time)}</small></li>)}</ul> : <p>No deferred reviews.</p>}
      </section>
      <section className="topic-queue-panel">
        <h2>Unavailable Telegram files</h2>
        {retryError && <p role="alert">{retryError}</p>}
        {queue.deferred_media.length ? <ul>{queue.deferred_media.flatMap(({ topic, files }) =>
          Object.values(files).map(file => {
            const key = `${topic}:${file.message_id}`;
            return <li key={key}>
              <strong>{topic} · {file.name}</strong>
              <small>Message {file.message_id} · {file.reason} · {dateTime(file.updated_at)}</small>
              <button type="button" disabled={file.retry_queued || submitting !== null}
                onClick={() => void retry(topic, file.message_id)}>
                {file.retry_queued ? "Retry queued" : submitting === key ? "Queuing retry…" : "Retry download"}
              </button>
            </li>;
          })
        )}</ul> : <p>No unavailable files.</p>}
      </section>
    </div>
  );
}

function QueueList({ title, topics }: { title: string; topics: string[] }) {
  return (
    <section className="topic-queue-panel">
      <h2>{title} ({topics.length})</h2>
      {topics.length ? <ol>{topics.map((topic, index) => <li key={topic + index}>{topic}</li>)}</ol> : <p>Queue empty.</p>}
    </section>
  );
}


const generationLabels: Record<string, string> = {
  "image.generate": "Image generation",
  "narrative.generate": "Narration generation",
  "codex.execute": "OpenCode",
};

function WorkloadPanels({ workload, error }: { workload: Workload | null; error: boolean }) {
  if (!workload) return <p role="status">{error ? "Training and generation status unavailable. Retrying…" : "Loading training and generation…"}</p>;
  return (
    <>
      {error && <p role="status">Refresh failed. Showing the last training and generation snapshot.</p>}
      <div className="topic-queue-columns">
        <section className="topic-queue-panel">
          <h2>OneTrainer</h2>
          {workload.training.length ? <ul>{workload.training.map(job => (
            <li key={job.id}>
              <strong>{job.name}</strong> · {job.paused ? "paused" : job.state.replace(/_/g, " ")}
              {job.detail && <small>{job.detail}</small>}
            </li>
          ))}</ul> : <p>No training jobs.</p>}
        </section>
        <section className="topic-queue-panel">
          <h2>Generation and OpenCode</h2>
          {workload.generation.length ? <ul>{workload.generation.map(job => (
            <li key={job.id}>
              <strong>{generationLabels[job.operation] ?? job.operation}</strong> · {job.state.replace(/_/g, " ")}
              <small>{job.engine ? job.engine + " · " : ""}{new Date(job.started_at ?? job.created_at).toLocaleString()}</small>
              {job.error_code && <small>{job.error_code}</small>}
            </li>
          ))}</ul> : <p>No generation or OpenCode jobs.</p>}
        </section>
      </div>
    </>
  );
}
