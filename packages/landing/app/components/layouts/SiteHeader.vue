<script setup lang="ts">
import { Download } from 'lucide-vue-next'
</script>

<template>
  <header class="sticky top-0 z-50 border-b border-white/8 bg-canvas/75 backdrop-blur-md">
    <div
      class="mx-auto flex h-16 max-w-7xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8"
    >
      <div class="flex items-center gap-6">
        <NuxtLink
          to="/"
          class="flex items-center gap-2.5 rounded-lg focus-visible:ring-2 focus-visible:ring-brand focus-visible:outline-none"
        >
          <TwirLogo size-class="h-8 w-8" />
          <span class="text-lg font-semibold tracking-tight text-white">TwirChat</span>
        </NuxtLink>

        <nav class="hidden items-center gap-1 md:flex" aria-label="Primary">
          <NuxtLink
            to="/#workspaces"
            class="rounded-lg px-3 py-1.5 text-sm font-medium text-ink-muted underline decoration-white/25 underline-offset-4 transition hover:bg-white/6 hover:text-white hover:decoration-white"
          >
            Workspaces
          </NuxtLink>
          <NuxtLink
            to="/#user-cards"
            class="rounded-lg px-3 py-1.5 text-sm font-medium text-ink-muted underline decoration-white/25 underline-offset-4 transition hover:bg-white/6 hover:text-white hover:decoration-white"
          >
            User Cards
          </NuxtLink>
          <NuxtLink
            to="/#obs"
            class="rounded-lg px-3 py-1.5 text-sm font-medium text-ink-muted underline decoration-white/25 underline-offset-4 transition hover:bg-white/6 hover:text-white hover:decoration-white"
          >
            OBS Remote
          </NuxtLink>
          <NuxtLink
            to="/#themes"
            class="rounded-lg px-3 py-1.5 text-sm font-medium text-ink-muted underline decoration-white/25 underline-offset-4 transition hover:bg-white/6 hover:text-white hover:decoration-white"
          >
            Themes
          </NuxtLink>
          <NuxtLink
            to="/#download"
            class="rounded-lg px-3 py-1.5 text-sm font-medium text-ink-muted underline decoration-white/25 underline-offset-4 transition hover:bg-white/6 hover:text-white hover:decoration-white"
          >
            Download
          </NuxtLink>
        </nav>
      </div>

      <div class="flex items-center gap-2">
        <Button href="#download" variant="primary" size="sm">
          <Download class="h-3.5 w-3.5" />
          <span>Download</span>
        </Button>
      </div>
    </div>
  </header>
</template>
