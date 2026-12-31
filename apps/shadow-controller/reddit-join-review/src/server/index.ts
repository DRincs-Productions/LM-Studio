import { context, reddit, settings } from '@devvit/web/server';
import type { ConversationData } from '@devvit/web/server';
import { Hono } from 'hono';

const app = new Hono();

function subredditOwns(entry: ConversationData & { owner?: { id?: string } }, subredditId: string) {
  // The SDK exposes `subreddit` in its type and preserves the Modmail wire field `owner`.
  const ownerId = entry.subreddit?.id ?? entry.owner?.id;
  return ownerId != null && ownerId.replace(/^t5_/, '') === subredditId.replace(/^t5_/, '');
}

function participantVersion(entry: ConversationData) {
  return entry.lastUserUpdate ?? entry.lastUpdated;
}

app.post('/external/join-review', async (c) => {
  const { subredditId, subredditName } = context;
  const target = await settings.get('targetSubreddit');
  if (!subredditName || !target || subredditId !== target) {
    return c.json({ error: 'Subreddit is not configured for review' }, 403);
  }

  const mail = reddit.modMail;
  const request = await c.req.json().catch(() => null);
  if (request?.operation === 'list') {
    const { conversationIds, conversations } = await mail.getConversations({
      subreddits: [subredditName], state: 'join_requests', sort: 'unread', limit: 25,
    });
    const candidates = conversationIds
      .map((id) => conversations[id])
      .filter((entry) => entry?.lastUnread && entry.id && participantVersion(entry)
        && !entry.participant?.isApproved && subredditOwns(entry, subredditId))
      .slice(0, 5)
      .map((entry) => ({ id: entry.id, version: participantVersion(entry) }));
    return c.json({ candidates });
  }

  const { id, version, operation, action } = request ?? {};
  if (typeof id !== 'string' || !/^[a-z0-9]{1,24}$/.test(id)
    || typeof version !== 'string' || !Number.isFinite(Date.parse(version))
    || !['read', 'settle'].includes(operation)
    || (operation === 'settle' && !['approve', 'archive', 'ignore', 'retry'].includes(action))) {
    return c.json({ error: 'Invalid review operation' }, 400);
  }

  const { conversation, user } = await mail.getConversation({ conversationId: id, markRead: false });
  if (!conversation || conversation.id !== id || !subredditOwns(conversation, subredditId)) {
    return c.json({ status: 'closed' });
  }
  const approved = conversation.participant?.isApproved || user?.approveStatus?.isApproved;
  const awaitingDecision = conversation.state === 'JoinRequests' && !approved;
  const archiveApproved = operation === 'settle' && action === 'approve' && approved
    && conversation.state !== 'Archived';
  if (!awaitingDecision && !archiveApproved) return c.json({ status: 'closed' });
  if (participantVersion(conversation) !== version) {
    // A reply may have arrived in the gap between fetching the text and marking it read.
    if (operation === 'settle' && awaitingDecision) await mail.unreadConversations([id]);
    return c.json({ status: 'changed' });
  }

  if (operation === 'read') {
    if (!conversation.lastUnread) return c.json({ status: 'already-read' });
    const participantId = conversation.participant?.id;
    const text = Object.values(conversation.messages)
      .filter((message) => participantId && message.author?.id === participantId && !message.isInternal)
      .sort((a, b) => (a.date ?? '').localeCompare(b.date ?? ''))
      .map((message) => message.bodyMarkdown ?? '')
      .join('\n\n')
      .replace(/(?:\/?u\/)[a-z\d_-]+/gi, '[username]');
    await mail.readConversations([id]);
    return c.json({ status: 'read', text: text.length <= 8_000 ? text : '' });
  }

  if (action === 'approve' && !approved) await mail.approveConversation(id);
  if (action === 'approve' || action === 'archive') await mail.archiveConversation(id);
  if (action === 'retry') await mail.unreadConversations([id]);
  return c.json({ status: 'settled' });
});

app.onError((_error, c) => c.json({ error: 'Modmail operation failed' }, 502));

export default app;
