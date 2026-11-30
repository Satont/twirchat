function previewRequested(): boolean {
  return process.env.TWIRCHAT_CHANGELOG_PREVIEW === '1'
}

export function shouldPreviewChangelog(): boolean {
  return previewRequested() && process.env.NODE_ENV !== 'production'
}

export function shouldReuseCachedReleaseNotes(): boolean {
  return previewRequested() && process.env.TWIRCHAT_RELEASE_NOTES_REFRESH !== '1'
}
