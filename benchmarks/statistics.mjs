// Median and nearest-rank tail percentiles, in milliseconds.
export function stats(rows) {
  const ok = rows.filter((r) => r[2] === 'ok')
  const errors = {}
  for (const r of rows)
    if (r[2] !== 'ok') errors[r[2]] = (errors[r[2]] ?? 0) + 1
  const quantile = (list, p) => {
    if (!list.length) return null
    const sorted = [...list].sort((a, b) => a - b)
    const rank = Math.ceil(p * sorted.length) - 1
    if (p === 0.5 && sorted.length % 2 === 0)
      return +((sorted[rank] + sorted[rank + 1]) / 2).toFixed(3)
    return +sorted[rank].toFixed(3)
  }
  const values = ok.map((r) => r[1])
  const bytes = ok.map((r) => r[3]).filter(Number.isFinite)
  return {
    n: rows.length,
    ok: ok.length,
    failed: rows.length - ok.length,
    errors,
    p50: quantile(values, 0.5),
    p95: quantile(values, 0.95),
    p99: ok.length >= 100 ? quantile(values, 0.99) : null,
    bytes: quantile(bytes, 0.5),
    marks: [...new Set(ok.map((r) => r[4]).filter(Number.isFinite))],
  }
}

const both = (fn) =>
  Object.fromEntries(['ts', 'rust'].map((key) => [key, fn(key)]))
export function summarize({ api, web, mobile, scale }) {
  const { blocks, meta } = api
  const endpoints = blocks.filter((b) => b.phase === 'api')
  const byCase = (list) =>
    [...new Set(list.flatMap((b) => b.rows.map((r) => r[0])))].map((name) => ({
      name,
      ...both((key) => {
        const relevant = list
          .filter((b) => b.key === key)
          .map((b) => b.rows.filter((r) => r[0] === name))
          .filter((rows) => rows.length)
        return {
          ...stats(relevant.flat()),
          medians: relevant.map((rows) => stats(rows).p50),
        }
      }),
    }))
  const clients = (rows) =>
    byCase(
      (rows ?? []).map((r) => ({
        key: r.key,
        rows: [[r.name, r.ms, r.status, null, r.calls]],
      })),
    )
  const byLoad = [
    ...new Set(blocks.filter((b) => b.phase === 'load').map((b) => b.c)),
  ].map((c) => ({
    c,
    ...both((key) => {
      const runs = blocks.filter(
        (b) => b.phase === 'load' && b.key === key && b.c === c,
      )
      const total = stats(runs.flatMap((b) => b.rows))
      const cpu = runs.every((b) => Number.isFinite(b.cpuMs))
      return {
        ...total,
        rps: (total.ok * 1000) / runs.reduce((s, b) => s + b.elapsed, 0),
        cpu: cpu ? runs.reduce((s, b) => s + b.cpuMs, 0) / total.n : null,
        rss: cpu ? Math.max(...runs.map((b) => b.rssMiB)) : null,
      }
    }),
  }))
  const sizes = [
    ...new Set(
      (scale ?? []).filter((b) => b.phase === 'size').map((b) => b.round),
    ),
  ]
  return {
    meta,
    range: [
      Math.min(...blocks.map((b) => b.load)),
      Math.max(...blocks.map((b) => b.load)),
    ],
    web: clients(web?.samples),
    chromium: web?.version,
    mobile: clients(mobile),
    api: byCase(endpoints),
    load: byLoad,
    mix: api.mix,
    all: both((key) =>
      stats(endpoints.filter((b) => b.key === key).flatMap((b) => b.rows)),
    ),
    scale: sizes.flatMap((size) =>
      byCase(scale.filter((b) => b.phase === 'size' && b.round === size)).map(
        (x) => ({ ...x, name: x.name + ' · ' + size }),
      ),
    ),
    register: byCase((scale ?? []).filter((b) => b.phase === 'register')),
  }
}
