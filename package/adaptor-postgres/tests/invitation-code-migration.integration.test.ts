import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_SQL_COLUMNS } from '@edaya/core'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { migrationDirectory } from './support/authorization-database'

test('link cutover closes queued delivery, retains membership and transport history, and issues no replacement', async () => {
  const db = new PGlite()
  const cutover = '0064_invitation_codes.sql'
  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort())
      await db.exec(readFileSync(join(migrationDirectory, file), 'utf8'))
    await db.exec(`
      INSERT INTO schools (id, name, short_name, time_zone, created_at) VALUES ('s','School','SCH','UTC',now());
      INSERT INTO account_invitations (id, school_id, kind, target_id, contact_channel, contact_value, token_hash, status, expires_at, created_by_staff_id, created_at, accepted_subject_id)
      VALUES ('p','s','staff','p','email','p@example.test','old-p','pending',now()+interval '7 days','staff',now(),null),
        ('a','s','staff','a','email','a@example.test','old-a','accepted',now(),'staff',now(),'existing-account');
      INSERT INTO notify.jobs (idempotency_key, tenant, delivery_id, job_kind, event_key, title, body, metadata, status)
      VALUES ('jp','s','p','invitation','account_invitation','Invite','Previous link','{"inviteUrl":"https://example.test/invite/old"}','pending'),
        ('ja','s','a','invitation','account_invitation','Invite','Previous link','{"inviteUrl":"https://example.test/invite/used"}','sent');
      INSERT INTO notify.job_recipients(idempotency_key,subject_id,channel,status,provider_message_id)
      VALUES ('ja','existing-account','email','sent','transport-history');
    `)
    await db.exec(readFileSync(join(migrationDirectory, cutover), 'utf8'))
    expect((await db.query('SELECT id,status,delivery_status,accepted_subject_id FROM account_invitations ORDER BY id')).rows).toEqual([
      { id: 'a', status: 'accepted', delivery_status: 'submitted', accepted_subject_id: 'existing-account' },
      { id: 'p', status: 'reissue_required', delivery_status: 'skipped', accepted_subject_id: null },
    ])
    expect((await db.query('SELECT delivery_id,status,body,metadata FROM notify.jobs ORDER BY delivery_id')).rows).toEqual([
      { delivery_id: 'a', status: 'sent', body: '', metadata: '{}' },
      { delivery_id: 'p', status: 'cancelled', body: '', metadata: '{}' },
    ])
    expect((await db.query('SELECT provider_message_id FROM notify.job_recipients')).rows).toEqual([{ provider_message_id: 'transport-history' }])
  }
  finally { await db.close() }
}, 60000)

test('formatted legacy links migrate to readable school-authored invitation copy', async () => {
  const db = new PGlite()
  const cutover = '0064_invitation_codes.sql'
  const repair = '0065_repair_invitation_template_links.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))
  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort())
      await migrate(file)
    await db.query('INSERT INTO schools (id, name, short_name, time_zone, created_at) VALUES ($1,$2,$3,$4,now())', ['s', 'School', 'SCH', 'UTC'])
    const event = { base_message: { title: 'School', body: 'News' }, rich_message: { subject: 'School', body: '{{announcementBody}}' }, simple_message: { body: 'News' } }
    const legacy = {
      rich_message: {
        subject: 'Welcome to {{schoolName}}',
        body: '<p>Bonjour</p><a href="{{inviteUrl}}"><strong>Join</strong></a><p>Office hours</p><A href="{{inviteUrl}}"><em>Enter</em></A>',
      },
      simple_message: { body: 'School office — {{inviteUrl}}' },
    }
    const columns = [...EVENT_NOTIFICATION_TEMPLATE_KEYS.map(key => NOTIFICATION_TEMPLATE_SQL_COLUMNS[key]), 'activity_reminder']
    await db.query(`INSERT INTO school_notification_templates (school_id, created_at, updated_at, account_invitation, ${columns.join(',')})
      VALUES ('s', now(), now(), $1::jsonb, ${columns.map(() => '$2::jsonb').join(',')})`, [JSON.stringify(legacy), JSON.stringify(event)])
    await migrate(cutover)
    await migrate(repair)
    // Read the stored JSON directly: the current store keeps only channel switches (migration 0076).
    const [school] = (await db.query<{ account_invitation: unknown, announcement_published: { rich_message: { body: string } } }>('SELECT account_invitation, announcement_published FROM school_notification_templates WHERE school_id = $1', ['s'])).rows
    expect(school?.account_invitation).toEqual({
      rich_message: { subject: legacy.rich_message.subject, body: '<p>Bonjour</p>{{invitationCode}}<p>Office hours</p>{{invitationCode}}' },
      simple_message: { body: 'School office — {{invitationCode}}' },
    })
    expect(school?.announcement_published.rich_message.body).toContain('{{announcementBody}}')
  }
  finally { await db.close() }
}, 60000)

test('retiring students closes only their open invitations and delivery jobs', async () => {
  const db = new PGlite()
  const cutover = '0067_retire_student_invitations.sql'
  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort())
      await db.exec(readFileSync(join(migrationDirectory, file), 'utf8'))
    await db.exec(`
      INSERT INTO schools (id,name,short_name,time_zone,created_at) VALUES ('s','School','SCH','UTC',now());
      INSERT INTO account_invitations (id,school_id,kind,target_id,contact_channel,contact_value,token_hash,status,expires_at,created_by_staff_id,delivery_status,accepted_subject_id,created_at)
      SELECT id,'s',kind,id,'email','a@example.test',id,status,now()+interval '7 days','staff',delivery,subject,now() FROM (VALUES
        ('open','student','pending','queued',NULL),('inflight','student','pending','queued',NULL),('legacy','student','reissue_required','skipped',NULL),
        ('accepted','student','accepted','submitted','existing'),('guardian','guardian','pending','queued',NULL)
      ) AS fixture(id,kind,status,delivery,subject);
      INSERT INTO notify.jobs (idempotency_key,tenant,delivery_id,job_kind,event_key,title,body,metadata,status)
      SELECT id,'s',id,'invitation','account_invitation','Invitation','','{}',CASE WHEN status='accepted' THEN 'sent' WHEN id='inflight' THEN 'sending' ELSE 'pending' END FROM account_invitations;
      INSERT INTO notify.job_recipients (idempotency_key,subject_id,channel,status)
      VALUES ('inflight','inflight','email','sending');
    `)
    await db.exec(readFileSync(join(migrationDirectory, cutover), 'utf8'))
    const result = await db.query(`SELECT i.id,i.status,i.delivery_status,i.accepted_subject_id,j.status AS job FROM account_invitations i JOIN notify.jobs j ON j.delivery_id=i.id ORDER BY i.id`)
    expect(result.rows).toEqual([
      { id: 'accepted', status: 'accepted', delivery_status: 'submitted', accepted_subject_id: 'existing', job: 'sent' },
      { id: 'guardian', status: 'pending', delivery_status: 'queued', accepted_subject_id: null, job: 'pending' },
      { id: 'inflight', status: 'revoked', delivery_status: 'uncertain', accepted_subject_id: null, job: 'cancelled' },
      { id: 'legacy', status: 'revoked', delivery_status: 'skipped', accepted_subject_id: null, job: 'cancelled' },
      { id: 'open', status: 'revoked', delivery_status: 'skipped', accepted_subject_id: null, job: 'cancelled' },
    ])
    await expect(db.query('UPDATE account_invitations SET status=$1 WHERE id=$2', ['pending', 'open'])).rejects.toThrow('student_invitations_closed')
  }
  finally { await db.close() }
}, 60000)

test('link cutover marks pending c1 code invitations reissue_required and migrates template placeholders', async () => {
  const db = new PGlite()
  const cutover = '0068_invitation_links.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))
  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort())
      await migrate(file)
    await db.exec(`
      INSERT INTO schools (id, name, short_name, time_zone, created_at) VALUES ('s','School','SCH','UTC',now());
      INSERT INTO account_invitations (id, school_id, kind, target_id, contact_channel, contact_value, token_hash, status, delivery_status, expires_at, created_by_staff_id, created_at, accepted_subject_id)
      VALUES ('pending-code','s','staff','t1','email','p@example.test','c1:abc','pending','queued',now()+interval '7 days','staff',now(),null),
        ('pending-link','s','guardian','t2','email','l@example.test','l1:xyz','pending','queued',now()+interval '7 days','staff',now(),null),
        ('accepted-code','s','staff','t3','email','a@example.test','c1:done','accepted','submitted',now(),'staff',now(),'existing-account');
      INSERT INTO notify.jobs (idempotency_key, tenant, delivery_id, job_kind, event_key, title, body, metadata, status)
      VALUES ('j-code','s','pending-code','invitation','account_invitation','Invite','Code','{"encryptedCode":"sealed"}','pending'),
        ('j-link','s','pending-link','invitation','account_invitation','Invite','Link','{"encryptedToken":"sealed"}','pending');
    `)
    await migrate(cutover)
    expect((await db.query('SELECT id,status,delivery_status,accepted_subject_id FROM account_invitations ORDER BY id')).rows).toEqual([
      { id: 'accepted-code', status: 'accepted', delivery_status: 'submitted', accepted_subject_id: 'existing-account' },
      { id: 'pending-code', status: 'reissue_required', delivery_status: 'skipped', accepted_subject_id: null },
      { id: 'pending-link', status: 'pending', delivery_status: 'queued', accepted_subject_id: null },
    ])
    expect((await db.query('SELECT delivery_id,status FROM notify.jobs ORDER BY delivery_id')).rows).toEqual([
      { delivery_id: 'pending-code', status: 'cancelled' },
      { delivery_id: 'pending-link', status: 'pending' },
    ])
  }
  finally { await db.close() }
}, 60000)
