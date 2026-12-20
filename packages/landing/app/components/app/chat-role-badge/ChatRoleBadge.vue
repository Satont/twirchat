<script setup lang="ts">
export type ChatRoleBadgeKind = 'mod' | 'vip' | 'sub' | 'broadcaster' | 'bot'
export type ChatRoleBadgePlatform = 'twitch' | 'kick'

const BADGE_META: Record<ChatRoleBadgeKind, { twitch: string; kick: string; label: string }> = {
  mod: { twitch: 'mod.png', kick: 'kick-mod.svg', label: 'Moderator' },
  vip: { twitch: 'vip.png', kick: 'kick-vip.svg', label: 'VIP' },
  broadcaster: { twitch: 'broadcaster.png', kick: 'kick-broadcaster.svg', label: 'Broadcaster' },
  sub: { twitch: 'sub.png', kick: 'kick-sub.svg', label: 'Subscriber' },
  bot: { twitch: 'bot.png', kick: 'kick-bot.svg', label: 'Bot' },
}

const props = withDefaults(
  defineProps<{
    role: ChatRoleBadgeKind
    platform?: ChatRoleBadgePlatform
  }>(),
  { platform: 'twitch' },
)

const {
  app: { baseURL },
} = useRuntimeConfig()

const meta = computed(() => BADGE_META[props.role])
const src = computed(() => {
  const file = props.platform === 'kick' ? meta.value.kick : meta.value.twitch
  return `${baseURL}images/badges/${file}`
})
</script>

<template>
  <img
    :src="src"
    :alt="meta.label"
    :title="meta.label"
    width="18"
    height="18"
    class="h-[18px] w-[18px] shrink-0 rounded-[2px] object-contain"
    draggable="false"
  />
</template>
