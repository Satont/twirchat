<script setup lang="ts">
import { Menu, X } from 'lucide-vue-next'
import { onMounted, onUnmounted, ref } from 'vue'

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

const mobileMenuOpen = ref(false)

function toggleMobileMenu(): void {
  mobileMenuOpen.value = !mobileMenuOpen.value
}

function closeMobileMenu(): void {
  mobileMenuOpen.value = false
}

function onKeyDown(event: KeyboardEvent): void {
  if (event.key === 'Escape') closeMobileMenu()
}

onMounted(() => {
  window.addEventListener('keydown', onKeyDown)
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeyDown)
})
</script>

<template>
  <header class="sticky top-0 z-50 border-b border-neutral-700 bg-black">
    <div
      class="mx-auto flex h-16 max-w-7xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8"
    >
      <div class="flex min-w-0 items-center gap-4 lg:gap-6">
        <NuxtLink
          to="/"
          class="group flex shrink-0 items-center gap-2.5 rounded-lg focus-visible:ring-2 focus-visible:ring-brand focus-visible:outline-none"
          @click="closeMobileMenu"
        >
          <TwirLogo
            size-class="h-8 w-8"
            class="transition-transform duration-500 group-hover:rotate-360"
          />
          <span class="text-lg font-semibold tracking-tight text-white">TwirChat</span>
        </NuxtLink>

        <nav class="hidden items-center gap-1 lg:flex" aria-label="Primary">
          <NuxtLink
            v-for="item in NAV_LINKS"
            :key="item.to"
            :to="item.to"
            class="rounded-lg px-2.5 py-1.5 text-sm font-medium whitespace-nowrap text-ink-muted transition hover:bg-white/6 hover:text-white"
          >
            {{ item.label }}
          </NuxtLink>
        </nav>
      </div>

      <button
        type="button"
        class="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-lg border border-white/10 bg-white/[0.04] text-ink-secondary transition hover:bg-white/10 hover:text-white focus-visible:ring-2 focus-visible:ring-brand focus-visible:outline-none lg:hidden"
        :aria-expanded="mobileMenuOpen"
        aria-controls="mobile-nav"
        :aria-label="mobileMenuOpen ? 'Close navigation menu' : 'Open navigation menu'"
        @click="toggleMobileMenu"
      >
        <X v-if="mobileMenuOpen" class="h-5 w-5" />
        <Menu v-else class="h-5 w-5" />
      </button>
    </div>

    <Transition name="mobile-nav">
      <nav
        v-if="mobileMenuOpen"
        id="mobile-nav"
        aria-label="Mobile navigation"
        class="border-t border-neutral-700 bg-black px-4 py-3 lg:hidden"
      >
        <div class="flex flex-col items-center gap-1">
          <NuxtLink
            v-for="item in NAV_LINKS"
            :key="item.to"
            :to="item.to"
            class="rounded-lg px-3 py-2 text-center text-sm font-medium text-ink-muted transition hover:bg-white/6 hover:text-white"
            @click="closeMobileMenu"
          >
            {{ item.label }}
          </NuxtLink>
        </div>
      </nav>
    </Transition>
  </header>
</template>

<style scoped>
.mobile-nav-enter-active,
.mobile-nav-leave-active {
  transition:
    opacity 180ms ease,
    transform 180ms ease;
}

.mobile-nav-enter-from,
.mobile-nav-leave-to {
  opacity: 0;
  transform: translateY(-8px);
}
</style>
