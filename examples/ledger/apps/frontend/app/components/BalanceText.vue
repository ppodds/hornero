<script setup lang="ts">
/**
 * A balance in words, never in color alone: positive is money others owe, negative is money owed
 * to others. `subject` says whose: 你 by default, empty where a table row already says.
 */
const props = withDefaults(defineProps<{ cents: number; subject?: string }>(), { subject: '你' })
const text = computed(() => {
  if (props.cents > 0) return `${props.subject}應收 ${formatMoney(props.cents)}`
  if (props.cents < 0) return `${props.subject}應付 ${formatMoney(-props.cents)}`
  return '已結清'
})
</script>

<template>
  <span :class="cents > 0 ? 'text-good-ink' : cents < 0 ? 'text-bad-ink' : 'text-ink-muted'">{{ text }}</span>
</template>
