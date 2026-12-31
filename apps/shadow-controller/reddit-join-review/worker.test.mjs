import { Database } from 'bun:sqlite';
import { expect, test } from 'bun:test';
import { processBatch } from './worker.mjs';

const version = '2026-12-31T12:00:00Z';

test('marks requests read before classifying and only settles the returned actions', async () => {
  using database = new Database(':memory:');
  const calls = [];
  const send = async (operation, entry) => {
    calls.push([operation, entry?.id, entry?.action]);
    if (operation === 'list') return { candidates: [{ id: 'a', version }, { id: 'b', version }] };
    if (operation === 'read') return { status: 'read', text: entry.id === 'a' ? 'Ciao, posso entrare?' : '.' };
    return { status: 'settled' };
  };
  const count = await processBatch(database, send, async (requests) => {
    expect(requests).toEqual([{ id: 'r1', text: 'Ciao, posso entrare?' }, { id: 'r2', text: '.' }]);
    expect(calls.map(([operation]) => operation)).toEqual(['list', 'read', 'read']);
    return { decisions: [{ id: 'r1', action: 'approve' }, { id: 'r2', action: 'archive' }] };
  });
  expect(count).toBe(2);
  expect(calls.slice(-2)).toEqual([['settle', 'a', 'approve'], ['settle', 'b', 'archive']]);
  expect(database.query('SELECT * FROM active').all()).toEqual([]);
});

test('restores unread status on a malformed batch instead of applying partial decisions', async () => {
  using database = new Database(':memory:');
  const settlements = [];
  const send = async (operation, entry) => {
    if (operation === 'list') return { candidates: [{ id: 'a', version }, { id: 'b', version }] };
    if (operation === 'read') return { status: 'read', text: 'Text' };
    settlements.push(entry.action);
    return { status: 'settled' };
  };
  await expect(processBatch(database, send, async () => ({
    decisions: [{ id: 'r1', action: 'approve' }, { id: 'r1', action: 'archive' }],
  }))).rejects.toThrow('Invalid request decision');
  expect(settlements).toEqual(['retry', 'retry']);
  expect(database.query('SELECT * FROM active').all()).toEqual([]);
});

test('retries an interrupted settlement before fetching another batch', async () => {
  using database = new Database(':memory:');
  await expect(processBatch(database, async (operation) => {
    if (operation === 'list') return { candidates: [{ id: 'a', version }] };
    if (operation === 'read') return { status: 'read', text: 'Patatina San Carlo' };
    throw new Error('Connection interrupted');
  }, async () => ({ decisions: [{ id: 'r1', action: 'approve' }] }))).rejects.toThrow('Connection interrupted');
  const calls = [];
  await processBatch(database, async (operation, entry) => {
    calls.push([operation, entry?.action]);
    return operation === 'settle' ? { status: 'settled' } : { candidates: [] };
  }, () => { throw new Error('No requests to classify'); });
  expect(calls).toEqual([['settle', 'approve'], ['list', undefined]]);
  expect(database.query('SELECT * FROM active').all()).toEqual([]);
});
