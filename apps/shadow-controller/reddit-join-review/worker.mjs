import { Database } from 'bun:sqlite';
import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';

const model = 'openai/gpt-6-luna';
const actions = new Set(['approve', 'archive', 'ignore']);
const run = promisify(execFile);

export function validateDecisions(output, requests) {
  const expected = new Set(requests.map(({ id }) => id));
  if (!output || typeof output !== 'object' || Object.keys(output).length !== 1
    || !Array.isArray(output.decisions) || output.decisions.length !== expected.size) {
    throw new Error('Invalid batch decisions');
  }
  for (const decision of output.decisions) {
    if (!decision || Object.keys(decision).length !== 2
      || !expected.delete(decision.id) || !actions.has(decision.action)) {
      throw new Error('Invalid request decision');
    }
  }
  return output.decisions;
}

async function review(skill, requests) {
  const directory = await mkdtemp(path.join(tmpdir(), 'shadow-reddit-review-'));
  const deny = [{ action: '*', resource: '*', effect: 'deny' }];
  const env = Object.fromEntries(Object.entries(process.env)
    .filter(([name]) => !/^(SHADOW_REDDIT_|OPENCODE_CONFIG)/i.test(name)));
  env.OPENCODE_DISABLE_PROJECT_CONFIG = 'true';
  env.OPENCODE_DISABLE_CLAUDE_CODE = 'true';
  env.OPENCODE_CONFIG_CONTENT = JSON.stringify({
    mcp: { servers: {} },
    permissions: deny,
    agents: {
      'reddit-join-review': {
        description: 'Classify private subreddit join requests.',
        mode: 'primary',
        model,
        permissions: deny,
      },
    },
  });
  try {
    const processRun = run(process.env.OPENCODE_EXECUTABLE || 'opencode', [
      '--standalone', 'run', '--archived', '--model', model, '--agent', 'reddit-join-review',
      '--format', 'json', '--',
      `${skill}\n\nClassify the request data provided on standard input.`,
    ], { cwd: directory, env, timeout: 120_000, maxBuffer: 256_000, windowsHide: true });
    processRun.child.stdin.on('error', () => {});
    processRun.child.stdin.end(JSON.stringify({ requests }));
    const { stdout } = await processRun;
    const events = stdout.trim().split(/\r?\n/).map((line) => JSON.parse(line));
    if (events.some(({ type }) => type === 'error' || type === 'tool_use')) {
      throw new Error('Unexpected OpenCode event');
    }
    const text = events.filter(({ type }) => type === 'text').map(({ part }) => part.text).join('');
    return JSON.parse(text);
  } catch {
    // CLI diagnostics can contain the input. Keep Modmail out of scheduler logs.
    throw new Error('OpenCode did not return valid review decisions');
  } finally {
    await rm(directory, { recursive: true, force: true, maxRetries: 3 }).catch(() => {});
  }
}

function createTransport(endpoint, token) {
  return async (operation, payload = {}) => {
    const response = await fetch(endpoint, {
      method: 'POST',
      redirect: 'error',
      headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ operation, ...payload }),
      signal: AbortSignal.timeout(10_000),
    });
    if (!response.ok) throw new Error(`Devvit ${operation} failed (HTTP ${response.status})`);
    return response.json();
  };
}

export async function processBatch(database, send, classify) {
  database.exec(`CREATE TABLE IF NOT EXISTS active (
    id TEXT PRIMARY KEY, version TEXT NOT NULL, action TEXT NOT NULL
  ) STRICT`);
  const insert = database.prepare("INSERT INTO active (id, version, action) VALUES (?, ?, 'retry')");
  const remove = database.prepare('DELETE FROM active WHERE id = ?');
  const update = database.prepare('UPDATE active SET action = ? WHERE id = ?');
  const settle = async () => {
    for (const entry of database.query('SELECT id, version, action FROM active ORDER BY rowid').all()) {
      const { status } = await send('settle', entry);
      if (!['settled', 'closed', 'changed'].includes(status)) throw new Error('Unknown settle status');
      remove.run(entry.id);
    }
  };

  await settle();
  const { candidates } = await send('list');
  if (!Array.isArray(candidates) || candidates.length > 5
    || new Set(candidates.map((entry) => entry?.id)).size !== candidates.length
    || candidates.some((entry) => typeof entry?.id !== 'string' || !/^[a-z0-9]{1,24}$/.test(entry.id)
      || typeof entry.version !== 'string' || !Number.isFinite(Date.parse(entry.version)))) {
    throw new Error('Invalid Devvit candidate list');
  }
  const requests = [];
  try {
    for (const entry of candidates) {
      insert.run(entry.id, entry.version);
      const result = await send('read', entry);
      if (['already-read', 'closed', 'changed'].includes(result.status)) {
        remove.run(entry.id);
        continue;
      }
      if (result.status !== 'read' || typeof result.text !== 'string' || result.text.length > 8_000) {
        throw new Error('Invalid Devvit read response');
      }
      requests.push({ id: `r${requests.length + 1}`, text: result.text, conversationId: entry.id });
    }
    const inputs = requests.filter(({ text }) => text.trim()).map(({ id, text }) => ({ id, text }));
    const output = inputs.length ? await classify(inputs) : { decisions: [] };
    const decisions = new Map(validateDecisions(output, inputs).map(({ id, action }) => [id, action]));
    database.transaction(() => {
      for (const { id, conversationId } of requests) {
        update.run(decisions.get(id) ?? 'ignore', conversationId);
      }
    })();
  } catch (error) {
    await settle();
    throw error;
  }
  await settle();
  return requests.length;
}

async function main() {
  if (process.env.SHADOW_REDDIT_ENABLED !== '1') return;
  const endpoint = new URL(process.env.SHADOW_REDDIT_ENDPOINT ?? '');
  if (endpoint.protocol !== 'https:' || !/^[a-z\d-]+-external\.devvit\.net$/.test(endpoint.hostname)
    || endpoint.pathname !== '/external/join-review' || endpoint.search || endpoint.hash
    || endpoint.username || endpoint.password || endpoint.port) {
    throw new Error('Expected the HTTPS Devvit join review endpoint');
  }
  const token = process.env.SHADOW_REDDIT_TOKEN;
  const skillFile = process.env.SHADOW_REDDIT_SKILL_FILE;
  if (!token?.startsWith('devvit_at_') || !skillFile) {
    throw new Error('Set the Devvit managed token and installed skill path');
  }
  const skill = await readFile(skillFile, 'utf8');
  const frontmatter = /^---\r?\n([\s\S]*?)\r?\n---/.exec(skill)?.[1];
  if (!frontmatter || !/^name: reddit-join-review\r?$/m.test(frontmatter)
    || !/^status: active\r?$/m.test(frontmatter)) {
    throw new Error('An active Reddit join review skill is required');
  }
  const data = process.env.SHADOW_REDDIT_DATA_DIR
    || path.join(process.env.LOCALAPPDATA || homedir(), 'ShadowController', 'reddit-join-review');
  const directory = path.join(data, endpoint.hostname);
  await mkdir(directory, { recursive: true });
  const lock = new Database(path.join(directory, 'worker-lock.sqlite3'));
  try {
    try {
      lock.exec('BEGIN IMMEDIATE');
    } catch (error) {
      if (error.code === 'SQLITE_BUSY') return;
      throw error;
    }
    const database = new Database(path.join(directory, 'active-batch.sqlite3'));
    try {
      const count = await processBatch(database, createTransport(endpoint, token),
        (requests) => review(skill, requests));
      if (count) console.log(`Reviewed ${count} Reddit join request(s).`);
    } finally {
      database.close();
    }
  } finally {
    lock.close();
  }
}

if (import.meta.main) {
  try {
    await main();
  } catch (error) {
    console.error(`Reddit join review stopped: ${error.message}`);
    process.exitCode = 1;
  }
}
