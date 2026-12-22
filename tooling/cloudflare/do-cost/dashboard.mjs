// Bundled with the model and fixture in dashboard.html for direct file:// use.
const el = id => document.getElementById(id)
const numbers = new Intl.NumberFormat('en-US', { maximumFractionDigits: 3 })
const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 2 })
const dollars = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' })
const num = numbers.format, short = compact.format, money = dollars.format
const size = gb => gb >= 1 ? short(gb) + ' GB' : gb >= 0.001 ? short(gb * 1000) + ' MB' : short(gb * 1e6) + ' KB'
const percent = fraction => Math.min(100, fraction * 100)
const bar = (color, fraction) => `<span class="bar"><i class="${color}" style="width:${percent(fraction)}%"></i></span>`
const stats = pairs => pairs.map(([key, value]) => `<div><small>${key}</small><strong>${value}</strong></div>`).join('')
const table = (columns, rows) => {
  const cells = (tag, row) => '<tr>' + row.map(v => `<${tag}>${v}</${tag}>`).join('') + '</tr>'
  return '<table><thead>' + cells('th', columns) + '</thead><tbody>' + rows.map(r => cells('td', r)).join('') + '</tbody></table>'
}
const entries = Object.entries
const names = Object.keys(start.classes)
const preset = el('preset')
for (const label of Object.keys(scenarios)) preset.add(new Option(label, label))
let result
const controls = new Map()
function field(parent, key, [def, min, max, label], primary = false) {
  const wrapper = document.createElement(primary ? 'div' : 'label')
  const input = document.createElement('input')
  const integer = ['schools', 'students', 'years', 'days'].includes(key)
  Object.assign(input, { name: key, type: 'number', min, max, step: integer ? 1 : 'any', required: true })
  input.setAttribute('aria-label', label + (key.includes('.') ? ' · ' + key.split('.')[0] : ''))
  input.addEventListener('input', () => {
    if (input.validity.valid) controls.get(key).sync?.()
    update()
  })
  if (!primary) wrapper.append(label, input)
  parent.append(wrapper)
  const control = { input, wrapper }
  controls.set(key, control)
  return control
}

// Keep small values reachable on wide ranges. Keyboard steps and the
// editable number field always use the metric's actual units.
function slider(key, title, step, logarithmic = false) {
  const [, min, max, label] = fields[key]
  const control = field(el('sliders'), key, fields[key], true)
  const { wrapper, input } = control
  wrapper.className = 'slider'
  input.id = key
  const caption = document.createElement('label')
  caption.htmlFor = key
  caption.textContent = title
  const range = document.createElement('input')
  const scale = n => logarithmic ? Math.log1p(n - min) : n - min
  const span = scale(max)
  Object.assign(range, { type: 'range', min: 0, max: span, step: 'any' })
  range.setAttribute('aria-label', label)
  wrapper.append(caption, input, range)
  control.sync = () => {
    const n = input.valueAsNumber
    range.value = scale(n)
    range.setAttribute('aria-valuetext', num(n))
    range.style.setProperty('--fill', percent(scale(n) / span) + '%')
  }
  function set(value) {
    const next = Math.round(value / step) * step
    input.value = Math.max(min, Math.min(max, Number(next.toFixed(5))))
    control.sync()
    update()
  }
  range.oninput = () => {
    const n = range.valueAsNumber
    set(min + (logarithmic ? Math.expm1(n) : n))
  }
  range.onkeydown = event => {
    const n = input.validity.valid ? input.valueAsNumber : min
    const keys = { ArrowUp: n + step, ArrowDown: n - step, ArrowRight: n + step, ArrowLeft: n - step,
      PageUp: n + 10 * step, PageDown: n - 10 * step, Home: min, End: max }
    if (Object.hasOwn(keys, event.key)) {
      event.preventDefault()
      set(keys[event.key])
    }
  }
}
slider('schools', 'Schools', 1, true)
slider('students', 'Students / school', 1, true)
slider('active', 'Active users %', 1)
slider('calls', 'Calls / user / day', 1, true)
slider('days', 'Days / month', 1)
slider('years', 'Years stored', 1, true)
slider('peak', 'Peak load ×', 1, true)
slider('ms', 'ms / DO call', 0.1, true)
for (const [key, def] of entries(fields))
  if (!controls.has(key)) field(el('parameters'), key, def)
for (const [key, value] of entries(weights)) field(el('mix'), key, [value, 0, 10000, key])

const ownership = {
  Account: 'One database per account for sessions, access checks and preferences.',
  Identifier: '31 local email registrations used 156 databases for contacts, destinations, session handles, verification codes and rate limits. Retained counts can grow with repeated sign-ins.',
  Platform: 'Shared directory, policy and invitation recovery.',
  School: 'One per school for rosters, permissions, enrollment and cross-year copies.',
  SchoolYear: 'One per school and year for attendance, timetables and grades.',
  SchoolFinance: 'One ledger per school across all retained years.',
  SchoolNotifications: 'One per school for inboxes, delivery claims and alarms.',
  SchoolAnalytics: 'One per school for dashboards, family views and directory queries.',
  Conversation: 'Each thread stores its messages, participants and read positions. SchoolNotifications checks access for each action. Instance count is the monthly average of existing threads plus half of new openings.',
  DeliveryLimiter: 'One provider quota scope for this simulation. Its counters are estimated.',
}
const views = {}
for (const name of names) {
  const obj = document.createElement('details')
  obj.className = 'object'
  obj.id = name
  obj.innerHTML = `<summary class="grid"><span class="name">${name}</span>
    <span class="instances"></span><span class="metric" data-label="Storage"></span>
    <span class="metric" data-label="Per instance"></span><span class="metric" data-label="Requests / mo"></span>
    <span class="metric" data-label="Peak req/s¹"></span><span class="price"></span></summary>
    <div class="inspect">
      <div class="row"><h3>${name}</h3><button>Reset class</button></div><p>${ownership[name]}</p>
      <div class="capacity"></div><div class="statline"></div>
      <div class="settings"></div>
      <h3>Requests handled this month</h3><div class="scroll"></div>
    </div>`
  el('objects').append(obj)
  const part = selector => obj.querySelector(selector)
  for (const [key, def] of entries(tuning)) field(part('.settings'), name + '.' + key, def)
  part('button').onclick = () => {
    for (const key in tuning) controls.get(name + '.' + key).input.value = 1
    update()
  }
  views[name] = { obj, cells: part('summary').children, capacity: part('.capacity'),
    stats: part('.statline'), sources: part('.scroll') }
  obj.ontoggle = () => { if (obj.open && result) inspect(name) }
}

function inspect(name) {
  const view = views[name]
  const r = result.byClass[name]
  const gauge = (label, display, fraction, color) => `<div><small>${label}</small>
    <div class="row ${fraction >= 1 ? 'high' : ''}"><b>${display}</b><span>${num(fraction * 100)}%</span></div>
    ${bar(color, fraction)}</div>`
  view.capacity.innerHTML = gauge('SQLite per instance', size(r.gb) + ' / ' + limits.gb + ' GB', r.gb / limits.gb, 'store') +
    gauge('Busiest instance · soft limit', num(r.peakRps) + ' / ' + num(limits.rps) + ' req/s', r.peakRps / limits.rps, 'load')
  view.stats.innerHTML = stats([
    ['Rows read', short(r.reads)], ['Rows written', short(r.writes)],
    ['Active time / call', num(r.ms) + ' ms'], ['Duration', short(r.duration) + ' GB-s'],
    ['Requests / instance / mo', r.objects ? short(r.requests / r.objects) : '—'],
  ])
  view.sources.innerHTML = table(['Source', 'Requests', 'Rows read', 'Rows written'],
    entries(r.sources).sort((a, b) => b[1].requests - a[1].requests).map(([label, row]) =>
      [label, num(row.requests), num(row.reads), num(row.writes)]))
}
function renderClasses() {
  const { usage, byClass, warnings } = result
  const status = el('status')
  status.classList.toggle('high', !!warnings.length)
  status.textContent = warnings.length ? warnings.join(' ') : '10 classes · Expand any row to inspect'
  for (const [name, r] of entries(byClass)) {
    const { cells, obj } = views[name]
    cells[1].textContent = num(Math.round(r.objects))
    cells[2].innerHTML = size(r.storage) + bar('store', r.storage / (usage.storage || 1))
    cells[3].textContent = r.objects ? size(r.gb) : '—'
    cells[3].classList.toggle('high', !!r.objects && r.gb >= limits.gb)
    cells[4].innerHTML = short(r.requests) + bar('load', r.requests / (usage.requests || 1))
    cells[5].textContent = num(r.peakRps)
    cells[5].classList.toggle('high', r.peakRps >= limits.rps)
    cells[6].textContent = money(r.allocatedUsd)
    if (obj.open) inspect(name)
  }
}
function renderSummary() {
  const { cost, dau, api, usage, workloads, perSchool, roster } = result
  const labels = ['DO requests', 'Duration (GB-s)', 'Rows read', 'Rows written', 'Storage (GB-month)']
  el('stats').innerHTML = stats([
    ['Students', short(result.students)], ['Daily active accounts', short(dau)], ['Public API calls', short(api)],
    ['DO requests', short(usage.requests)], ['SQLite storage', size(usage.storage)], ['Peak API req/s', num(result.peakRps)],
  ])
  el('bill').innerHTML = table(['Meter', 'Usage', 'Included', 'Excess', 'Cost'], Object.values(cost.lines)
    .map((line, i) => [labels[i], num(line.used), num(line.included), num(line.excess), money(line.usd)]))
  el('total').textContent = money(cost.usd)
  el('unit').textContent = money(perSchool) + ' per school'
  el('plan').textContent = money(cost.withPlan) + ' with the shared $5 plan'
  const sorted = entries(workloads).sort((a, b) => b[1].writes - a[1].writes)
  const [top, row] = sorted[0]
  el('detail').textContent = usage.writes ? `${top} accounts for ${(100 * row.writes / usage.writes).toFixed(1)}% of writes.` : ''
  el('basis').textContent = `${roster.basis} · ${num(workloads['Open thread'].volume)} modeled thread openings. Before multipliers, a new Conversation uses ${size(roster.bytes.Conversation / 1e9)} and ${num(roster.threadWrites)} writes. Existing threads use the same starting size. Adjust Conversation storage for longer histories.`
  const { previousUsd, savingsUsd, savingsPercent } = result.comparison
  const change = savingsUsd >= 0 ? 'savings' : 'increase'
  el('savings').textContent = `With school-wide replication ${money(previousUsd)}/mo · Estimated ${change} ${money(Math.abs(savingsUsd))}/mo` +
    (savingsPercent == null ? '' : ` (${Math.abs(savingsPercent).toFixed(1)}%)`)
  el('workloads').innerHTML = table(['Workload', 'Events', 'DO requests', 'Reads', 'Writes'],
    sorted.map(([label, r]) => [label, short(r.volume), short(r.requests), short(r.reads), short(r.writes)]))
}
function update() {
  const collect = (defs, prefix = '') => Object.fromEntries(Object.keys(defs)
    .map(k => [k, controls.get(prefix + k).input.valueAsNumber]))
  try {
    const classes = Object.fromEntries(names.map(name => [name, collect(tuning, name + '.')]))
    result = simulate(fixture, { ...collect(fields), mix: collect(weights), classes })
    result.comparison = comparison(replicated, result)
    el('error').textContent = ''
    el('save').disabled = false
  } catch (err) {
    el('error').textContent = err.message + ' Showing last valid estimate.'
    el('save').disabled = true
    return
  }
  renderClasses()
  renderSummary()
}
function load(label, config = scenarios[label]) {
  preset.value = label
  const params = simulate(fixture, config).inputs
  for (const [key, control] of controls) {
    const [name, prop] = key.split('.')
    control.input.value = prop ? params.classes[name][prop] : params[key] ?? params.mix[key]
    control.sync?.()
  }
  update()
}
const sampleClasses = Object.keys(fixture.storage.cohorts[30][1].bytes)
el('samples').innerHTML = table(['Students', 'Years', ...sampleClasses, 'Writes / thread'],
  entries(fixture.storage.cohorts).flatMap(([n, samples]) => entries(samples).map(([years, r]) =>
    [n, years, ...sampleClasses.map(name => size(r.bytes[name] / 1e9)), num(r.opening.Conversation[2])])))
el('compare').innerHTML = table(['Preset', 'API calls', 'DO requests', 'Storage', 'DO cost'],
  entries(scenarios).map(([name, params]) => {
    const r = simulate(fixture, params)
    return [`<button>${name}</button>`, short(r.api), short(r.usage.requests), size(r.usage.storage), money(r.cost.usd)]
  }))
el('compare').onclick = event => { if (event.target.matches('button')) load(event.target.textContent) }
preset.onchange = () => load(preset.value)
el('reset').onclick = () => load(preset.value)
el('save').onclick = () => {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([JSON.stringify(result, null, 2)], { type: 'application/json' }))
  a.download = 'edaya-do-estimate.json'
  a.click()
  setTimeout(() => URL.revokeObjectURL(a.href), 1000)
}
load(scenario, start)
