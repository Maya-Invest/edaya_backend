import {
  CI_GRADES,
  CI_MATTERS,
  CI_SUBJECTS,
} from '../../edaya_backend/package/domain-service/src/capabilities/documents/catalog-label'
const grades = Object.values(CI_GRADES)
  .map((g) => g.shortLabel)
  .sort((a, b) => b.fr.length - a.fr.length)
const subjects = Object.entries(CI_SUBJECTS).map(([code, v]) => ({
  code,
  ...v,
}))
const matters = Object.entries(CI_MATTERS).map(([fr, en]) => ({ fr, en }))
await Bun.write(
  'compatibility/document-labels.json',
  JSON.stringify({ grades, subjects, matters }, null, 2) + '\n',
)
