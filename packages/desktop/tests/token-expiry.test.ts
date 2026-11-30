import { expect, test } from 'bun:test'

import { tokenExpiresAt } from '../src/auth/token-expiry'

const now = () => 1_000_999

test('account token expiry adds relative seconds to the floored epoch time', () => {
  expect(tokenExpiresAt(90, now)).toBe(1090)
  expect(tokenExpiresAt(0, now)).toBe(1000)
  expect(tokenExpiresAt(-1.5, now)).toBe(998.5)
})

test('missing token expiry does not read the clock', () => {
  expect(
    tokenExpiresAt(undefined, () => {
      throw new Error('Missing expiry must not read the clock.')
    }),
  ).toBeUndefined()
})
