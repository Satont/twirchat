<script setup lang="ts">
import {
  Bot,
  Columns2,
  Contact,
  LayoutList,
  Menu,
  Palette,
  Radio,
  Scale,
  SlidersHorizontal,
  X,
} from 'lucide-vue-next'
import { onMounted, onUnmounted, ref, type Component } from 'vue'

interface NavLink {
  to: string
  label: string
  icon: Component
}

const NAV_LINKS: NavLink[] = [
  { to: '/#workspaces', label: 'Workspaces', icon: Columns2 },
  { to: '/#user-cards', label: 'User Cards', icon: Contact },
  { to: '/#obs', label: 'OBS Remote', icon: Radio },
  { to: '/#bots', label: 'Bots', icon: Bot },
  { to: '/#chat-density', label: 'Layouts', icon: LayoutList },
  { to: '/#chat-appearance', label: 'Appearance', icon: SlidersHorizontal },
  { to: '/#themes', label: 'Themes', icon: Palette },
  { to: '/#compare', label: 'Compare', icon: Scale },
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
  <header class="sticky top-0 z-50 border-b border-white/8 bg-canvas/75 backdrop-blur-md">
    <div
      class="mx-auto flex h-16 max-w-7xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8"
    >
      <div class="flex min-w-0 items-center gap-4 lg:gap-6">
        <NuxtLink
          to="/"
          class="flex shrink-0 items-center gap-2.5 rounded-lg focus-visible:ring-2 focus-visible:ring-brand focus-visible:outline-none"
          @click="closeMobileMenu"
        >
          <TwirLogo size-class="h-8 w-8" />
          <span class="text-lg font-semibold tracking-tight text-white">TwirChat</span>
        </NuxtLink>

        <nav class="hidden items-center gap-1 lg:flex" aria-label="Primary">
          <NuxtLink
            v-for="item in NAV_LINKS"
            :key="item.to"
            :to="item.to"
            class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-medium whitespace-nowrap text-ink-muted transition hover:bg-white/6 hover:text-white"
          >
            <component :is="item.icon" class="h-3.5 w-3.5 shrink-0 opacity-75" aria-hidden="true" />
            <span>{{ item.label }}</span>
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
        class="border-t border-white/8 bg-canvas/95 px-4 py-3 backdrop-blur-md lg:hidden"
      >
        <div class="flex flex-col gap-1">
          <NuxtLink
            v-for="item in NAV_LINKS"
            :key="item.to"
            :to="item.to"
            class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium text-ink-muted transition hover:bg-white/6 hover:text-white"
            @click="closeMobileMenu"
          >
            <component :is="item.icon" class="h-4 w-4 shrink-0 opacity-75" aria-hidden="true" />
            <span>{{ item.label }}</span>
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
    opacity 0.16s ease,
    transform 0.18s ease;
}

.mobile-nav-enter-from,
.mobile-nav-leave-to {
  opacity: 0;
  transform: translateY(-6px);
}
</style>
