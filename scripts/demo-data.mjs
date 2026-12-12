// Produce the exact, reviewable input accepted by the staging Worker.
// No contact information from the test directory may reach a live provider.
import { readFileSync } from 'node:fs'
import { seed } from '../tests/client-school.mjs'

export async function demoData() {
  const data = JSON.parse(
    readFileSync('tests/demo-ci.json', 'utf8'),
    (key, value) => (/email|phone/i.test(key) ? undefined : value),
  )
  for (const [list, id, role] of [
    ['staffMembers', 'ci-st8', 'staff'],
    ['teachers', 'ci-t1', 'teacher'],
    ['guardians', 'ci-g1', 'guardian'],
  ]) {
    // Only these three actors receive login profiles. Use placeholders
    // until the private Worker resolves the operator's verified accounts.
    data.entities[list].find((person) => person.id === id).email = role
  }
  const { schools, platform, objects } = await seed(data, async (role) => role)
  for (const school of schools) {
    for (const row of [
      ...school.staff,
      ...(school.teachers ?? []),
      ...(school.guardians ?? []),
    ])
      delete row.email
  }
  return JSON.stringify({
    schools,
    tenants: platform.schools,
    portrait: objects[0].bytes.toString('base64'),
  })
}
