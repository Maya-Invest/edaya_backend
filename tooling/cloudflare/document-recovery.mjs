// Loaded only by document-failure-test. Deliver alarms explicitly so rollback
// and the next wake can be observed before Miniflare retries the job.
export class RecoverySchool {
  constructor(state, env, School, render) {
    this.storage = state.storage
    this.renders = 0
    const quickAction = async (...args) => {
      this.renders++
      this.beforeRender.push(await this.storage.getAlarm())
      if (this.overtake) {
        // Deliver the stale PDF while a replacement attempt is still rendering.
        // The attempt must match even when the document status has not changed.
        if (!this.replacement) {
          this.expire()
          this.replacement = this.school.alarm()
          await Promise.race([this.overtake.promise, this.replacement])
          return new Response('%PDF-1.4\n%stale\n%%EOF')
        }
        this.overtake.resolve()
        await this.original
      }
      return render('ready', ...args)
    }
    this.school = new School(state, { ...env, BROWSER: { quickAction } })
  }

  alarm() {}

  expire() {
    this.storage.sql.exec(`UPDATE documents SET doc=json_set(doc,'$.lease','2000-01-01T00:00:00Z')
      WHERE state='rendering'`)
  }

  async fetch(request) {
    if (request.url !== 'https://local.invalid/tick') return this.school.fetch(request)
    const { sql } = this.storage
    const fault = await request.text()
    if (fault === 'billing') {
      sql.exec("INSERT OR REPLACE INTO object_jobs(kind,token) VALUES('billing',1)")
    }
    if (fault === 'claim' || fault === 'billing') {
      // Fail reservation after the lease update, exercising a real rollback.
      sql.exec(`CREATE TRIGGER interrupt BEFORE INSERT ON object_cleanup
        BEGIN SELECT RAISE(ABORT,'claim interrupted'); END`)
    }
    if (fault === 'finish') {
      // The attachment has already been bound in this transaction.
      sql.exec(`CREATE TRIGGER interrupt BEFORE UPDATE ON documents
        WHEN NEW.state='ready' BEGIN SELECT RAISE(ABORT,'finish interrupted'); END`)
    }
    if (fault === 'retry') {
      this.expire()
      // Force one rollback and reader invalidation in each guarded transaction.
      const rendering = 'v1/{"schoolAnalytics":"eden"}'
      const ready = 'v1/{"schoolFinance":"eden"}'
      for (const target of [rendering, ready]) {
        sql.exec(`INSERT OR REPLACE INTO object_subscriptions(target,scope,resource,until_ms)
          VALUES(?,'school','eden',?)`, target, Date.now() + 300000)
      }
      sql.exec(`CREATE TRIGGER interrupt AFTER UPDATE ON documents BEGIN
        UPDATE object_subscriptions SET dirty=1 WHERE scope='school' AND target=CASE NEW.state
          WHEN 'rendering' THEN '${rendering}' WHEN 'ready' THEN '${ready}' END; END`)
    }
    this.overtake = fault === 'overtaken' ? Promise.withResolvers() : null
    this.replacement = null
    this.beforeRender = []
    await this.storage.deleteAlarm()
    const start = Date.now()
    let failed = false
    try {
      this.original = this.school.alarm()
      await this.original
      if (this.replacement) await this.replacement
    } catch {
      failed = true
    } finally {
      sql.exec('DROP TRIGGER IF EXISTS interrupt')
    }
    const alarm = await this.storage.getAlarm()
    return Response.json({
      failed,
      renders: this.renders,
      wake: alarm,
      beforeRender: this.beforeRender,
      start,
      end: Date.now(),
      attachments: sql.exec('SELECT storage_key FROM attachments').toArray().map(r => r.storage_key),
      cleanup: sql.exec('SELECT key FROM object_cleanup').toArray().map(r => r.key),
    })
  }
}
