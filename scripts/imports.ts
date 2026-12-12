import { IMPORT_TEMPLATES } from '../../edaya_backend/package/domain-core/src/index'
await Bun.write(
  'compatibility/import-templates.json',
  JSON.stringify(IMPORT_TEMPLATES) + '\n',
)
