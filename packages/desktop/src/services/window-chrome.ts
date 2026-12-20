export type WindowChromeStyle = 'native' | 'windows'

export interface WindowChromeEnvironment {
  platform?: NodeJS.Platform
  override?: string
}

/**
 * Resolves whether the React shell draws custom Windows caption controls.
 * Real Windows always uses custom chrome; non-Windows hosts may opt into
 * preview chrome via `TWIRCHAT_WINDOW_CHROME=windows` for isolated visual QA.
 */
export function resolveWindowChromeStyle(
  env: WindowChromeEnvironment = {
    platform: process.platform,
    override: process.env.TWIRCHAT_WINDOW_CHROME,
  },
): WindowChromeStyle {
  if (env.override === 'native') return 'native'
  if (env.override === 'windows') return 'windows'
  return (env.platform ?? process.platform) === 'win32' ? 'windows' : 'native'
}

/**
 * Only actual Windows windows request GPUI's frameless transparent titlebar.
 * Linux and macOS keep their platform-managed frames even during chrome preview.
 */
export function usesTransparentNativeTitlebar(
  env: WindowChromeEnvironment = {
    platform: process.platform,
    override: process.env.TWIRCHAT_WINDOW_CHROME,
  },
): boolean {
  return (
    (env.platform ?? process.platform) === 'win32' && resolveWindowChromeStyle(env) === 'windows'
  )
}
