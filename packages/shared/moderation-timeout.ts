export const TWITCH_TIMEOUT: Readonly<{ minSeconds: number; maxSeconds: number }> = {
  minSeconds: 1,
  maxSeconds: 1_209_600,
}

export const KICK_TIMEOUT: Readonly<{ minSeconds: number; maxSeconds: number }> = {
  minSeconds: 60,
  maxSeconds: 604_800,
}

/** Kick accepts whole minutes; round up so a timeout never ends earlier than requested. */
export function kickTimeoutMinutes(seconds: number): number {
  return Math.ceil(seconds / 60)
}
