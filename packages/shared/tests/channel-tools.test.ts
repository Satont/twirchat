import { expect, test } from 'bun:test'

import {
  ChatToolsError,
  isPlatformCommandName,
  parseCommandDuration,
  parseCommandInteger,
  parseSlashCommand,
  splitCommandArguments,
} from '../channel-tools'

test('slash syntax preserves free-form arguments and keeps command membership separate', () => {
  const argument = 'target\tfirst  line\nsecond line'
  expect(parseSlashCommand(` \t/TIMEOUT  ${argument}  `)).toEqual({ name: 'timeout', argument })
  expect(splitCommandArguments(argument)).toEqual(['target', 'first', 'line', 'second', 'line'])
  expect(parseSlashCommand('/pause  ')).toEqual({ name: 'pause', argument: '' })
  expect(splitCommandArguments('')).toEqual([])
  expect(isPlatformCommandName('timeout')).toBe(true)
  expect(isPlatformCommandName('pause')).toBe(false)
  expect(isPlatformCommandName('constructor')).toBe(false)
  for (const text of ['', 'timeout', '//timeout', '/timeout1', '/timeout! target', '/ſlow']) {
    expect(parseSlashCommand(text)).toBeNull()
  }
})

test('command integers require decimal digits and enforce inclusive safe bounds', () => {
  expect(parseCommandInteger('000', 'count', 180, 0)).toBe(0)
  expect(parseCommandInteger('180', 'count', 180)).toBe(180)
  expect(() => parseCommandInteger('+1', 'count', 180)).toThrow('count must be an integer.')
  expect(() => parseCommandInteger('9007199254740992', 'count', Number.MAX_SAFE_INTEGER)).toThrow(
    'count must be between 1 and 9007199254740991.',
  )
})

test('command durations accept bare seconds and compound units with caller bounds', () => {
  expect(parseCommandDuration('60', 'duration', 604_800, 60)).toBe(60)
  expect(parseCommandDuration('1H30m15S', 'duration', 604_800)).toBe(5415)
  expect(parseCommandDuration('1w', 'duration', 604_800, 60)).toBe(604_800)
  expect(parseCommandDuration('0m', 'duration', 120, 0)).toBe(0)
  expect(() => parseCommandDuration('59s', 'duration', 604_800, 60)).toThrow(
    'duration must be between 60 and 604800.',
  )
  expect(() => parseCommandDuration('1.5h', 'duration', 604_800)).toThrow(ChatToolsError)
  expect(() => parseCommandDuration('1.5h', 'duration', 604_800)).toThrow(
    'Invalid duration. Use seconds or 10m / 1h.',
  )
  expect(new ChatToolsError('Invalid command.').status).toBe(400)
})
