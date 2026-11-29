import { DEFAULT_BACKEND_URL } from '../src/backend-endpoints'
import { buildRelease } from './build-release'

await buildRelease([
  process.env.RELEASE_VERSION ?? '0.0.1-local',
  process.env.BACKEND_URL ?? process.env.CHATRIX_BACKEND_URL ?? DEFAULT_BACKEND_URL,
])
