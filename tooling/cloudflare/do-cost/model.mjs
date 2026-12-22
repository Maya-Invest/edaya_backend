// Workers Paid, SQLite. https://developers.cloudflare.com/durable-objects/platform/pricing/
// [monthly allowance, billable unit, USD per unit]
export const prices = {
  requests: [1e6, 1e6, 0.15],
  duration: [400000, 1e6, 12.50],
  reads: [25e9, 1e6, 0.001],
  writes: [50e6, 1e6, 1],
  storage: [5, 1, 0.20],
}
export const plan = 5
export const limits = { rps: 1000, gb: 10 }

export function bill(usage) {
  const lines = {}
  let mills = 0
  for (const [key, [included, unit, rate]] of Object.entries(prices)) {
    const used = usage[key]
    if (!(Number.isFinite(used) && used >= 0)) throw Error('Invalid usage for ' + key)
    // Remove arithmetic noise at exact boundaries before rounding overage up.
    const excess = Math.max(0, Number(used.toPrecision(15)) - included)
    const units = Math.ceil(excess / unit)
    const cost = units * Math.round(rate * 1000)
    lines[key] = { used, included, excess, units, usd: cost / 1000 }
    mills += cost
  }
  return { lines, usd: mills / 1000, withPlan: mills / 1000 + plan }
}

// [default, min, max, label]. Percentages are entered as 0–100.
export const fields = {
  schools: [100, 1, 100000, 'Schools'],
  students: [1500, 1, 100000, 'Students per school'],
  accounts: [1.2, 0, 10, 'Accounts per student'],
  active: [25, 0, 100, 'Daily active accounts (%)'],
  calls: [61, 0, 10000, 'API calls per active day'],
  days: [22, 0, 31, 'Active days per month'],
  hours: [8, 0.1, 24, 'Active hours per day'],
  peak: [26, 1, 1000, 'Peak multiplier'],
  share: [10, 0, 100, 'Busiest school share (%)'],
  current: [95, 0, 100, 'Current year share (%)'],
  years: [5, 1, 100, 'Years retained'],
  identifiers: [5, 0, 10000, 'Retained Identifier DBs per account'],
  threads: [0.1, 0, 100, 'Existing threads per student'],
  storageFactor: [1, 0, 100, 'Storage multiplier'],
  ms: [10, 0, 60000, 'Effective active ms per call'],
  reads: [1, 0, 1000, 'Read multiplier'],
  writes: [1, 0, 1000, 'Write multiplier'],
  retries: [0, 0, 100, 'Extra DO attempts (%)'],
  deliveries: [0.2, 0, 1000, 'Deliveries per active day'],
  refreshes: [12, 0, 10000, 'Refreshes per school day'],
  refreshWrites: [100, 0, 1e7, 'Writes per refresh'],
  alarms: [2, 0, 10000, 'Alarms per school day'],
}
export const defaults = Object.fromEntries(Object.entries(fields).map(([k, [v]]) => [k, v]))
// Relative frequency, normalized to the requested daily API volume.
export const weights = {
  'Session restore': 1, 'Access token': 1, Profiles: 1, Permissions: 1,
  'Shell counts': 2, 'Staff context': 1, Dashboard: 1, Students: 1,
  'Student search': 0.5, Teachers: 0.5, Guardians: 0.5, Children: 2,
  'Family home': 6, 'Teacher edit': 0.05, Balance: 1, Inbox: 2,
  'Open thread': 0.02, Thread: 1,
  Assignments: 4, Roster: 6, Timetable: 7, 'Child timetable': 20.43, Attendance: 1,
}
export const scenarios = {
  Baseline: {},
  '1,000 schools': { schools: 1000 },
  'One large school': { schools: 1, students: 10000, share: 100 },
  'Year rollover': { current: 50, years: 6, refreshes: 200, refreshWrites: 5000 },
  'Attendance rush': { peak: 80, mix: { Attendance: 25 } },
  'Report publication': { calls: 90, reads: 5, refreshes: 100, refreshWrites: 5000, mix: { Dashboard: 20 } },
  Announcement: { deliveries: 4, retries: 10, mix: { Inbox: 15, 'Open thread': 0.2 } },
  'Session surge': { calls: 150, mix: { 'Session restore': 90, 'Access token': 45 } },
}

function inputs(overrides, definitions) {
  const result = {}
  for (const key of Object.keys(overrides)) {
    if (!Object.hasOwn(definitions, key)) throw Error('Unknown input ' + key)
  }
  for (const [key, [def, min, max, label]] of Object.entries(definitions)) {
    const n = Object.hasOwn(overrides, key) ? overrides[key] : def
    if (!Number.isFinite(n) || n < min || n > max ||
        (['schools', 'students', 'days', 'years'].includes(key) && !Number.isInteger(n)))
      throw Error(`${label} must be between ${min} and ${max}.`)
    result[key] = n
  }
  return result
}

export const tuning = {
  traffic: [1, 0, 100, 'Requests ×'],
  size: [1, 0, 100, 'Storage ×'],
  time: [1, 0, 100, 'Active time ×'],
}

// Measured roster sizes and new-thread initialization. Interpolate between
// samples, hold the smallest school constant, extend the last slope for stress tests.
function rosterProfile({ cohorts }, students, years) {
  const [lo, hi] = students <= 300 ? [30, 300] : [300, 1500]
  const x = (Math.max(30, students) - lo) / (hi - lo)
  const y = (years - 1) / 4
  const lerp = (a, b, t) => a + (b - a) * t
  function estimate(metric) {
    const at = n => lerp(metric(cohorts[n][1]), metric(cohorts[n][5]), y)
    return Math.round(lerp(at(lo), at(hi), x))
  }
  const bytes = Object.fromEntries(Object.keys(cohorts[30][1].bytes)
    .map(name => [name, estimate(sample => sample.bytes[name])]))
  const sampled = Object.hasOwn(cohorts, students) && Object.hasOwn(cohorts[students], years)
  const outside = students < 30 || students > 1500 || years > 5
  function counters(key) {
    const sample = cohorts[30][1][key]
    if (!sample) return null
    return Object.fromEntries(Object.keys(sample).map(name => [name,
      [0, 1, 2].map(i => Math.max(0, estimate(s => s[key][name][i])))]))
  }
  const opening = counters('opening'), reading = counters('reading')
  return { bytes, opening, reading,
    threadWrites: opening?.Conversation[2] ?? estimate(s => s.threadWrites),
    threadReads: opening?.Conversation[1] ?? estimate(s => s.threadReads),
    schoolReads: opening?.School[1] ?? estimate(s => s.schoolReads),
    basis: sampled ? 'Measured roster' : outside ? 'Outside measured range' : 'Interpolated roster' }
}

export function simulate(fixture, { mix = {}, classes = {}, ...overrides } = {}) {
  if (!mix || typeof mix !== 'object' || Array.isArray(mix)) throw Error('Expected an operation mix object')
  if (!classes || typeof classes !== 'object' || Array.isArray(classes)) throw Error('Expected class settings')
  const p = inputs(overrides, fields)
  const frequency = inputs(mix, Object.fromEntries(Object.entries(weights)
    .map(([k, v]) => [k, [v, 0, 10000, k]])))
  const totalWeight = Object.values(frequency).reduce((a, b) => a + b, 0)
  if (!totalWeight) throw Error('Give at least one operation a positive weight.')
  const students = p.schools * p.students
  const accounts = students * p.accounts
  const dau = accounts * p.active / 100
  const activeDays = dau * p.days
  const api = activeDays * p.calls
  const peakFactor = p.days ? p.peak / (p.days * p.hours * 3600) : 0
  const share = Math.max(1 / p.schools, p.share / 100)
  const yearShare = p.years === 1 ? 1 : Math.max(p.current / 100, (1 - p.current / 100) / (p.years - 1))
  const opened = api * frequency['Open thread'] / totalWeight
  const threads = students * p.threads + opened / 2
  const byClass = {}
  const settings = {}
  const roster = rosterProfile(fixture.storage, p.students, p.years)
  const sizing = { ...fixture.bytes, ...roster.bytes }
  // Platform history and the limiter's retained reservation volume remain estimates.
  sizing.Platform += Math.max(0, students - 30) * 200
  sizing.DeliveryLimiter = Math.max(fixture.storage.limiterBytes, 1e6)
  function owner(name, objects, hotShare) {
    const options = Object.hasOwn(classes, name) ? classes[name] : {}
    if (!options || typeof options !== 'object' || Array.isArray(options)) throw Error('Invalid settings for ' + name)
    const scale = settings[name] = inputs(options, tuning)
    const gb = sizing[name] * p.storageFactor * scale.size / 1e9
    byClass[name] = { objects, hotShare, gb, storage: gb * objects, sources: {}, ms: p.ms * scale.time,
      requests: 0, duration: 0, reads: 0, writes: 0, peakRps: 0 }
  }
  owner('Account', accounts, 1 / Math.max(1, dau))
  owner('Identifier', accounts * p.identifiers, 1 / Math.max(1, dau))
  owner('Platform', 1, 1)
  owner('School', p.schools, share)
  owner('SchoolYear', p.schools * p.years, share * yearShare)
  owner('SchoolFinance', p.schools, share)
  owner('SchoolNotifications', p.schools, share)
  owner('SchoolAnalytics', p.schools, share)
  owner('Conversation', threads, Math.min(1, share / Math.max(1, threads / p.schools)))
  owner('DeliveryLimiter', 1, 1)
  for (const key of Object.keys(classes))
    if (!Object.hasOwn(byClass, key)) throw Error('Unknown class ' + key)

  const workloads = {}
  function add(label, volume, receivers, scheduled = false) {
    const row = { volume, requests: 0, reads: 0, writes: 0 }
    for (const [name, [calls, reads, writes]] of Object.entries(receivers)) {
      const target = byClass[name]
      const multiplier = (1 + p.retries / 100) * settings[name].traffic
      const attempts = volume * multiplier
      const usage = { requests: calls * attempts, reads: reads * attempts * p.reads,
        writes: writes * attempts * p.writes }
      for (const [key, value] of Object.entries(usage)) {
        target[key] += value
        row[key] += value
      }
      target.sources[label] = usage
      target.peakRps += scheduled ? calls * multiplier
        : usage.requests * peakFactor * target.hotShare
    }
    workloads[label] = row
  }
  for (const [name, weight] of Object.entries(frequency)) {
    const receivers = fixture.operations[name]
    // The archived calibration scaled just three counters. Keep its original
    // calculation so the same inputs reproduce the previous estimate exactly.
    let measured = receivers
    if (name === 'Thread') measured = roster.reading ?? receivers
    if (name === 'Open thread') measured = roster.opening ?? {
      ...receivers,
      Conversation: [receivers.Conversation[0], roster.threadReads, roster.threadWrites],
      School: [receivers.School[0], roster.schoolReads, receivers.School[2]],
    }
    add(name, api * weight / totalWeight, measured)
  }

  // Additional estimated work outside the captured HTTP sample.
  add('Dispatch', activeDays * p.deliveries, {
    SchoolNotifications: [2, 20, 8], DeliveryLimiter: [1, 2, 2],
  })
  add('Refresh', p.schools * p.days * p.refreshes, {
    School: [1, p.refreshWrites, 2], Platform: [1, 10, 4], SchoolYear: [1, 10, p.refreshWrites],
  })
  add('Alarm', p.schools * p.days * p.alarms, { SchoolNotifications: [1, 10, 1] })
  add('Maintenance', 30 * 24 * 12, { Account: [1, 5, 0], Platform: [2, 10, 0] }, true)

  const usage = { requests: 0, duration: 0, reads: 0, writes: 0, storage: 0 }
  const warnings = []
  for (const [name, row] of Object.entries(byClass)) {
    // Effective time excludes overlap on the same instance.
    row.duration = row.requests * row.ms / 1000 * 0.128
    for (const key of Object.keys(usage)) usage[key] += row[key]
    if (row.peakRps >= limits.rps) warnings.push(name + ' reaches the soft request limit.')
    if (row.objects && row.gb >= limits.gb) warnings.push(name + ' reaches the SQLite size limit.')
  }
  const cost = bill(usage)
  // Attribute each metered charge by share of usage, after pooling allowances.
  for (const row of Object.values(byClass)) {
    row.allocatedUsd = Object.entries(cost.lines).reduce((sum, [key, line]) =>
      sum + (line.used ? line.usd * row[key] / line.used : 0), 0)
  }
  return { inputs: { ...p, mix: frequency, classes: settings }, students, accounts, dau, api, peakRps: api * peakFactor,
    usage, cost, perSchool: cost.usd / p.schools, perActiveDay: activeDays ? cost.usd / activeDays : null,
    byClass, workloads, warnings, roster }
}

// Compare whole bills. Allowances and rounding apply once per scenario.
export function comparison(replicated, result) {
  const previous = simulate(replicated, result.inputs)
  const previousUsd = previous.cost.usd
  const savingsUsd = Number((previousUsd - result.cost.usd).toFixed(3))
  return { previousUsd, savingsUsd, savingsPercent: previousUsd ? 100 * savingsUsd / previousUsd : null,
    previousUsage: previous.usage, previousThreadBytes: previous.roster.bytes.Conversation,
    previousThreadWrites: previous.roster.threadWrites }
}
