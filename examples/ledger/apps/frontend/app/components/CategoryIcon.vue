<script setup lang="ts">
/** A category's emoji on a wash of its color. The name always sits beside it in the UI. */
withDefaults(defineProps<{ icon: string; color: string; size?: 'sm' | 'md' | 'lg' }>(), {
  size: 'md',
})
</script>

<template>
  <span
    class="grid shrink-0 place-items-center rounded-xl"
    :class="{
      'size-7 text-sm': size === 'sm',
      'size-9 text-lg': size === 'md',
      'size-11 text-xl': size === 'lg',
    }"
    :style="{ backgroundColor: `${color}26`, boxShadow: `inset 0 0 0 1px ${color}40` }"
    aria-hidden="true"
  >
    {{ icon }}
  </span>
</template>
