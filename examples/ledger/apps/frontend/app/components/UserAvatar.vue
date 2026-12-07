<script setup lang="ts">
import type { UserRef } from '~/composables/useApi'

/** The first letter of a name in a circle, tinted by the user id so people stay apart. */
const props = withDefaults(defineProps<{ user: UserRef; size?: 'sm' | 'md' }>(), { size: 'md' })
const TINTS = ['bg-sky-100 text-sky-800', 'bg-amber-100 text-amber-800', 'bg-emerald-100 text-emerald-800', 'bg-rose-100 text-rose-800', 'bg-violet-100 text-violet-800', 'bg-lime-100 text-lime-800']
const tint = computed(() => TINTS[props.user.id % TINTS.length])
const initial = computed(() => [...props.user.display_name.trim()][0]?.toUpperCase() ?? '?')
</script>

<template>
  <span
    class="grid shrink-0 place-items-center rounded-full font-semibold"
    :class="[tint, size === 'sm' ? 'size-6 text-[11px]' : 'size-8 text-sm']"
    aria-hidden="true"
  >
    {{ initial }}
  </span>
</template>
