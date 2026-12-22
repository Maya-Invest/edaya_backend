// Convert a successful --do-profile run into the portable simulator inputs.
import { readFileSync } from 'node:fs'

const raw = JSON.parse(readFileSync('.local/bench/do-profile.json'))
const bytes = {}
const operations = {}
function calls(sample) {
  return Object.values(sample).reduce((sum, row) => sum + row.calls, 0)
}
for (const [name, { warm }] of Object.entries(raw)) {
  // Use the median call count, keeping all counters from the same request.
  const quiet = warm.toSorted((a, b) => calls(a) - calls(b))[Math.floor(warm.length / 2)]
  operations[name] = Object.fromEntries(Object.entries(quiet).map(([owner, row]) => {
    const { calls, reads, writes, maxBytes } = row
    if (![calls, reads, writes, maxBytes].every(Number.isSafeInteger) || !maxBytes)
      throw Error(`Invalid receiver counters for ${name} / ${owner}`)
    bytes[owner] = Math.max(bytes[owner] ?? 0, maxBytes)
    return [owner, [calls, reads, writes]]
  }))
}
// Shared policy is cached on every warm path. Include the Platform DB seen
// on initial requests without charging the initial calls on each operation.
bytes.Platform = Math.max(...Object.values(raw).map(({ first }) => first.Platform?.maxBytes ?? 0), bytes.Platform ?? 0)
if (!bytes.Platform) throw Error('Missing Platform size')
const { storage } = process.argv.includes("--storage")
  ? await import("./storage-snapshot.mjs")
  : JSON.parse(readFileSync(new URL("./fixture.json", import.meta.url)))
console.log(JSON.stringify({ bytes, operations, storage }, null, 2)
  .replace(/\[\s+(\d+),\s+(\d+),\s+(\d+)\s+\]/g, '[$1, $2, $3]'))
