import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>

export async function conversations(
  staff: Client,
  teacher: Client,
  family: Client,
  studentId: string,
  expected: unknown,
) {
  const q = family.queries
  const school = staff.queries
  const teach = teacher.queries
  const g = family.commands
  const s = staff.commands
  const t = teacher.commands
  const teacherId = 'teacher-id',
    guardianId = 'guardian-id',
    classGroupId = 'a'
  const recipients = await q.listConversationRecipients({ studentId })
  assert.equal(recipients.schoolAvailable, true)
  assert.equal(recipients.schoolName, 'School eden')
  assert.deepEqual(recipients.teachers, [
    { id: teacherId, name: 'Jules Cole', subjects: ['Literature'] },
  ])
  assert.deepEqual(
    await teach.listTeacherGuardianRecipients({ studentId, classGroupId }),
    { guardians: [{ id: guardianId, name: 'Alex Test' }] },
  )
  await assert.rejects(q.listConversationRecipients({ studentId: 's3' }), {
    status: 403,
  })
  await assert.rejects(
    teach.listTeacherGuardianRecipients({ studentId: 's3', classGroupId }),
    { status: 403 },
  )
  const message = {
    studentId,
    destination: 'teacher' as const,
    teacherId,
    subject: '  Trip  ',
    body: '  What time? ',
    requestId: 'trip',
  }
  const [started, repeated] = await Promise.all([
    g.startConversation(message),
    g.startConversation(message),
  ])
  assert.deepEqual(started, repeated)
  assert.equal(started.subject, 'Trip')
  assert.equal(started.lastMessage, 'What time?')
  assert.deepEqual([...started.assignmentIds].sort(), ['home-a', 'lit-a'])
  assert.equal(started.version, 1)
  assert.equal(started.status, 'awaiting_school')
  const thread = { conversationId: started.id }
  await assert.rejects(g.startConversation({ ...message, body: 'different' }), {
    status: 409,
    code: 'COMMAND_REPLAY_CONFLICT',
  })
  assert.equal((await teach.getUnreadConversationCount({})).count, 1)
  assert.equal((await q.getUnreadConversationCount({})).count, 0)
  assert.equal((await school.getUnresolvedConversationCount({})).count, 1)
  const review = (await school.getConversation(thread)).conversation
  assert.equal(review.allowedActions.reply, false)
  assert.equal(review.allowedActions.resolve, false)
  const reply = {
    ...thread,
    expectedVersion: 1,
    body: 'Meeting at nine',
    requestId: 'time',
  }
  await assert.rejects(s.replyConversation(reply), { status: 403 })
  await assert.rejects(t.resolveConversation(reply), { status: 403 })
  const sent = await t.replyConversation(reply)
  assert.equal(sent.version, 2)
  assert.equal(sent.status, 'awaiting_guardian')
  assert.deepEqual(await t.replyConversation(reply), sent)
  await assert.rejects(
    g.replyConversation({ ...reply, requestId: 'obsolete' }),
    { status: 409, code: 'CONVERSATION_CHANGED' },
  )
  const read = await q.getConversation({ ...thread, limit: 1 })
  assert.equal(read.hasMore, true)
  assert.equal(read.conversation.unread, true)
  assert.equal(read.messages[0].sequence, 2)
  assert.equal(read.messages[0].authorName, 'Jules Cole')
  const first = await q.getConversation({
    ...thread,
    beforeSequence: 2,
    limit: 1,
  })
  assert.equal(first.hasMore, false)
  assert.equal(first.messages[0].sequence, 1)
  await assert.rejects(
    g.markConversationRead({ ...thread, throughSequence: 3 }),
    { status: 409, code: 'CONVERSATION_READ_INVALID' },
  )
  await g.markConversationRead({ ...thread, throughSequence: 2 })
  await g.markConversationRead({ ...thread, throughSequence: 1 })
  const consumed = await q.getUnreadConversationCount({})
  const unread = await teach.getUnreadConversationCount({})
  assert.deepEqual(consumed, { count: 0 })
  assert.equal((await teach.getUnreadConversationCount({})).count, 1)
  await t.markConversationRead({ ...thread, throughSequence: 1 })
  const reminder = {
    studentId,
    classGroupId,
    guardianId,
    requestId: 'homework',
    body: 'Bring a book',
    subject: 'Homework',
  }
  const assigned = await t.startTeacherConversation(reminder)
  assert.deepEqual(await t.startTeacherConversation(reminder), assigned)
  assert.equal(assigned.status, 'awaiting_guardian')
  const help = await g.startConversation({
    requestId: 'info',
    destination: 'school',
    subject: 'Office hours',
    body: 'Open on Friday?',
  })
  const office = { conversationId: help.id }
  await assert.rejects(teach.getConversation(office), { status: 403 })
  assert.equal((await school.getUnresolvedConversationCount({})).count, 3)
  const filtered = await school.listConversations({
    destination: 'school',
    order: 'oldest_awaiting',
    search: 'friday',
  })
  assert.equal(filtered.total, 1)
  assert.equal(filtered.unreadCount, 1)
  assert.deepEqual(filtered.items[0].allowedActions, {
    reply: true,
    resolve: true,
    reason: null,
  })
  const answer = await s.replyConversation({
    ...office,
    requestId: 'answer',
    expectedVersion: 1,
    body: 'Until noon.',
  })
  const resolution = {
    ...office,
    requestId: 'close',
    expectedVersion: answer.version,
  }
  const closed = await s.resolveConversation(resolution)
  assert.equal(closed.status, 'resolved')
  assert.equal(closed.version, 3)
  assert.equal(closed.lastSequence, 2)
  assert.deepEqual(await s.resolveConversation(resolution), closed)
  assert.deepEqual(await school.getUnresolvedConversationCount({}), {
    count: 2,
  })
  const page = await q.listConversations({ limit: 1, offset: 1 })
  assert.equal(page.total, 3)
  assert.equal(page.unreadCount, 2)
  assert.equal(page.items.length, 1)
  assert.deepEqual(
    (await q.listConversations({ status: 'resolved' })).items.map(
      (row) => row.id,
    ),
    [closed.id],
  )
  const replay = await g.startConversation(message)
  assert.deepEqual(replay, sent)
  assert.deepEqual(
    {
      review: review.allowedActions,
      version: sent.version,
      reply: sent.status,
      more: read.hasMore,
      author: read.messages[0].authorName,
      read: consumed,
      unread,
      filtered: filtered.items[0].allowedActions,
      closed: closed.status,
      unresolved: await school.getUnresolvedConversationCount({}),
      total: page.total,
      count: page.unreadCount,
      replayVersion: replay.version,
    },
    expected,
  )
  console.log(
    'PASS school and teacher threads, oversight, concurrent replay, history, unread cursors, stale reply, filtering and resolution',
  )
  return { thread, office }
}
