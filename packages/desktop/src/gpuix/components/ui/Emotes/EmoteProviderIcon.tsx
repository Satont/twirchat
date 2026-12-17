import logos from '../../../assets/emote-provider-logos.json'

export type EmoteProviderIconSource = 'seventv' | 'bttv' | 'ffz'

const LOGOS: Record<EmoteProviderIconSource, string> = {
  seventv: logos.sevenTvPngBase64,
  bttv: logos.bttvPngBase64,
  ffz: logos.ffzPngBase64,
}

export function EmoteProviderIcon({
  provider,
  size,
}: {
  provider: EmoteProviderIconSource
  size: number
}) {
  return (
    <img
      testId={`emote-provider-icon-${provider}`}
      alt={provider}
      src={`data:image/png;base64,${LOGOS[provider]}`}
      objectFit="contain"
      style={{
        width: size,
        height: size,
        flexShrink: 0,
        borderRadius: Math.round(size / 4),
        userSelect: 'none',
      }}
    />
  )
}
