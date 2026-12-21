<script setup lang="ts">
interface NavLink {
  to: string
  label: string
}

const NAV_LINKS: NavLink[] = [
  { to: '/#workspaces', label: 'Workspaces' },
  { to: '/#user-cards', label: 'User Cards' },
  { to: '/#obs', label: 'OBS Remote' },
  { to: '/#bots', label: 'Bots' },
  { to: '/#chat-density', label: 'Layouts' },
  { to: '/#chat-appearance', label: 'Appearance' },
  { to: '/#themes', label: 'Themes' },
  { to: '/#compare', label: 'Compare' },
]
</script>

<template>
  <header class="sticky top-0 z-50 border-b border-white/8 bg-canvas/75 backdrop-blur-md">
    <div
      class="mx-auto flex h-16 max-w-7xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8"
    >
      <div class="flex min-w-0 items-center gap-4 lg:gap-6">
        <NuxtLink
          to="/"
          class="flex shrink-0 items-center gap-2.5 rounded-lg focus-visible:ring-2 focus-visible:ring-brand focus-visible:outline-none"
        >
          <TwirLogo size-class="h-8 w-8" />
          <span class="text-lg font-semibold tracking-tight text-white">TwirChat</span>
        </NuxtLink>

        <nav class="hidden items-center gap-0.5 md:flex lg:gap-1" aria-label="Primary">
          <NuxtLink
            v-for="item in NAV_LINKS"
            :key="item.to"
            :to="item.to"
            class="rounded-lg px-2 py-1.5 text-xs font-medium whitespace-nowrap text-ink-muted underline decoration-white/25 underline-offset-4 transition hover:bg-white/6 hover:text-white hover:decoration-white lg:px-3 lg:text-sm"
          >
            {{ item.label }}
          </NuxtLink>
        </nav>
      </div>
    </div>
  </header>
</template>
