export function tokenExpiresAt(expiresIn?: number, now = Date.now): number | undefined {
  return expiresIn === undefined ? undefined : Math.floor(now() / 1000) + expiresIn
}
