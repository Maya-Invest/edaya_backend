// Local fixtures load the Rust module directly, without the staging entry
// point that aliases the active classes and retires the original exports.
export function fixtureClass(name) {
  if (name === 'PlatformV2') return 'Platform'
  if (name === 'SchoolV2') return 'School'
  return name
}
