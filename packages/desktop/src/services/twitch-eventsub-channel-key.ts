export function eventSubChannelKey(channelSlug: string): string {
  return channelSlug.trim().replace(/^#/u, '').toLowerCase()
}
