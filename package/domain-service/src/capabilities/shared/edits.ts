/** Applies a partial edit command: omitted fields keep their value and `null` clears an optional field. */
export function applyEdits<T extends object>(data: T, changes: object): T {
  const next = { ...data } as Record<string, unknown>
  for (const [key, value] of Object.entries(changes)) {
    if (value !== undefined)
      next[key] = value === null ? undefined : value
  }
  return next as T
}
