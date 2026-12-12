import { STAFF_INVITE_PERMISSION_PRESETS } from '../../edaya_backend/package/domain-service/src/capabilities/onboarding/default-access-roles'
await Bun.write(
  'compatibility/permission-presets.json',
  JSON.stringify(STAFF_INVITE_PERMISSION_PRESETS) + '\n',
)
