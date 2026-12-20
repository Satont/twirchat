<script setup lang="ts">
const AVATAR_FILES: Record<string, string> = {
  satont: 'satont.webp',
  lanxre: 'lanxre.webp',
  alexue4: 'alexue4.png',
  infybtw: 'infybtw.png',
  twirapp: 'twirapp.png',
  twirbot: 'twirapp.png',
}

const props = withDefaults(
  defineProps<{
    name: string
    sizeClass?: string
    roundedClass?: string
    fallbackBg?: string
    fallbackText?: string
  }>(),
  {
    sizeClass: 'h-7 w-7',
    roundedClass: 'rounded-full',
    fallbackBg: '#a78bfa',
    fallbackText: '#141319',
  },
)

const {
  app: { baseURL },
} = useRuntimeConfig()

const avatarSrc = computed(() => {
  const key = props.name.replace(/^@/, '').toLowerCase()
  const file = AVATAR_FILES[key]
  return file ? `${baseURL}images/avatars/${file}` : null
})

const initial = computed(() => props.name.replace(/^@/, '').slice(0, 1).toUpperCase())
</script>

<template>
  <img
    v-if="avatarSrc"
    :src="avatarSrc"
    :alt="name"
    :class="[sizeClass, roundedClass, 'shrink-0 object-cover']"
    draggable="false"
  />
  <span
    v-else
    :class="[
      sizeClass,
      roundedClass,
      'inline-flex shrink-0 items-center justify-center text-[11px] font-bold',
    ]"
    :style="{ backgroundColor: fallbackBg, color: fallbackText }"
  >
    {{ initial }}
  </span>
</template>
