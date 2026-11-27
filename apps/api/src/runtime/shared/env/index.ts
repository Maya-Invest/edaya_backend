export { inferRuntimeKind, prepareRuntimeBindings } from "@/runtime/shared/env/bindings";
export {
  platformBootstrapEmails,
  resolveAccountInvitationsEnabled,

  resolveWebappOrigin,
  shouldAllowPublicSchoolRegistration,
} from "@/runtime/shared/env/derived";
export {
  resolveDatabaseUrl,
  usesHyperdriveBinding,
} from "@/runtime/shared/env/hyperdrive";
export { resolveRepoLocalDatabaseUrl, resolveRepoLocalDataPath, resolveRepoRoot } from "@/runtime/shared/env/repo-root";
export {
  type Environment,
  EnvSchema,
  parseEnv,
  parseRuntimeEnv,
} from "@/runtime/shared/env/schema";
