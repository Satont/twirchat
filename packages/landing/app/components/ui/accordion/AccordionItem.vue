<script setup lang="ts">
import { ChevronDown } from 'lucide-vue-next'
import { computed, inject } from 'vue'

import { accordionContextKey } from './consts'
import type { AccordionItemProps } from './types'

const props = withDefaults(defineProps<AccordionItemProps>(), {
  open: false,
  disabled: false,
  index: undefined,
})

const emit = defineEmits<{
  'update:open': [value: boolean]
  toggle: [value: boolean]
}>()

const context = inject(accordionContextKey, null)

const isOpen = computed(() => {
  if (props.index !== undefined && context) return context.isOpen(props.index)
  return props.open
})

function onToggle(): void {
  if (props.disabled) return
  if (props.index !== undefined && context) {
    context.toggle(props.index)
    return
  }
  const next = !props.open
  emit('update:open', next)
  emit('toggle', next)
}
</script>

<template>
  <div class="rounded-2xl border border-white/8 bg-surface">
    <button
      type="button"
      class="flex w-full cursor-pointer items-center gap-3 p-4 text-left transition hover:bg-white/[0.02] disabled:cursor-default"
      :aria-expanded="isOpen"
      :disabled="props.disabled"
      @click="onToggle"
    >
      <span
        v-if="props.icon"
        class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-brand/30 bg-brand/12 text-brand-soft"
      >
        <component :is="props.icon" class="h-4 w-4" />
      </span>
      <span class="min-w-0 flex-1">
        <span class="block text-sm font-semibold text-white">{{ props.title }}</span>
        <span v-if="props.subtitle" class="block text-[11px] text-ink-subtle">{{
          props.subtitle
        }}</span>
      </span>
      <span
        v-if="props.meta"
        class="shrink-0 rounded-md border border-white/10 bg-white/5 px-2 py-0.5 font-mono text-[10px] text-ink-muted"
      >
        {{ props.meta }}
      </span>
      <ChevronDown
        class="h-4 w-4 shrink-0 text-ink-muted transition-transform duration-200"
        :class="isOpen ? 'rotate-180' : ''"
      />
    </button>

    <div
      class="grid transition-[grid-template-rows,opacity] duration-300 ease-out"
      :class="isOpen ? 'grid-rows-[1fr] opacity-100' : 'grid-rows-[0fr] opacity-0'"
    >
      <div class="overflow-hidden">
        <div class="px-4 pb-4">
          <p v-if="props.description" class="text-xs leading-relaxed text-ink-muted">
            {{ props.description }}
          </p>
          <slot />
        </div>
      </div>
    </div>
  </div>
</template>
