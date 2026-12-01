import { run } from './runtime'

await run(['git', 'config', 'core.hooksPath', '.githooks'], { quiet: true })
await run(['git', 'config', 'blame.ignoreRevsFile', '.git-blame-ignore-revs'], { quiet: true })
