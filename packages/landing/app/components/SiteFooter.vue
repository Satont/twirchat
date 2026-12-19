<script setup lang="ts">
import { TWIR_APP_URL } from '~/data/landing'
</script>

<template>
  <footer class="border-t border-white/[0.08] bg-canvas">
    <div
      class="mx-auto flex max-w-7xl flex-col items-start justify-between gap-6 px-4 py-10 sm:flex-row sm:items-center sm:px-6 lg:px-8"
    >
      <div class="flex items-center gap-3">
        <TwirLogo size-class="h-7 w-7" />
        <div>
          <div class="text-sm font-semibold text-white">TwirChat</div>
          <p class="text-xs text-ink-subtle">
            Native desktop chat client for Twitch, Kick, VK Video Live &amp; YouTube.
          </p>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-5 text-xs text-ink-muted">
        <a
          :href="TWIR_APP_URL"
          target="_blank"
          rel="noopener noreferrer"
          class="transition hover:text-white"
        >
          twir.app
        </a>
        <NuxtLink to="/#workspaces" class="transition hover:text-white">Workspaces</NuxtLink>
        <NuxtLink to="/#obs" class="transition hover:text-white">OBS Remote</NuxtLink>
        <NuxtLink to="/#download" class="transition hover:text-white">Download</NuxtLink>
      </div>
    </div>
  </footer>
</template>
