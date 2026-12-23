<script setup lang="ts">
import { provide, ref, watch } from 'vue'

import { accordionContextKey } from './consts'

const props = withDefaults(
  defineProps<{
    modelValue?: number | null
    multiple?: boolean
    defaultOpen?: number[]
  }>(),
  {
    modelValue: 0,
    multiple: false,
    defaultOpen: () => [],
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: number | null]
}>()

function initialOpen(): Set<number> {
  if (props.multiple) {
    return new Set(props.defaultOpen.length > 0 ? props.defaultOpen : [])
  }
  return new Set(props.modelValue === null ? [] : [props.modelValue])
}

const openItems = ref<Set<number>>(initialOpen())

watch(
  () => props.modelValue,
  (value) => {
    if (props.multiple) return
    openItems.value = new Set(value === null ? [] : [value])
  },
)

function toggle(index: number): void {
  if (props.multiple) {
    const next = new Set(openItems.value)
    if (next.has(index)) next.delete(index)
    else next.add(index)
    openItems.value = next
    return
  }

  const next = openItems.value.has(index) ? null : index
  openItems.value = new Set(next === null ? [] : [next])
  emit('update:modelValue', next)
}

function isOpen(index: number): boolean {
  return openItems.value.has(index)
}

provide(accordionContextKey, { toggle, isOpen })
</script>

<template>
  <div class="flex flex-col gap-3">
    <slot />
  </div>
</template>
