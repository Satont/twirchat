const REPOSITORY = 'Satont/twirchat'

export const RELEASE_REPOSITORY_URL = `https://github.com/${REPOSITORY}`

export function releasePageUrl(version: string): string {
  return `${RELEASE_REPOSITORY_URL}/releases/tag/v${version}`
}

export function releaseNotesApiUrl(version: string): string {
  return `https://api.github.com/repos/${REPOSITORY}/releases/tags/v${version}`
}
