<script setup lang="ts">
/**
 * A headline number: label, value, and the change against the previous month. The delta's
 * color says whether the change is good (income up, expense down), and its arrow and words say
 * it too, so color never carries it alone.
 */
const props = defineProps<{
  label: string
  /** In minor units. */
  value: number
  previous?: number | null
  /** Which direction is good news. */
  goodWhen: 'up' | 'down'
  series?: 'income' | 'expense'
  note?: string
}>()

const delta = computed(() => {
  if (props.previous == null) return null
  const diff = props.value - props.previous
  if (diff === 0) return { direction: 'flat' as const, text: '與上月持平', good: null }
  const direction = diff > 0 ? ('up' as const) : ('down' as const)
  const percent =
    props.previous === 0 ? null : Math.round((Math.abs(diff) / Math.abs(props.previous)) * 100)
  const amount = formatMoney(Math.abs(diff))
  const text = `較上月${direction === 'up' ? '增加' : '減少'} ${percent == null ? amount : `${percent}%`}`
  return { direction, text, good: direction === props.goodWhen }
})
</script>

<template>
  <div class="card p-5" role="group" :aria-label="label">
    <div class="flex items-center gap-2 text-sm text-ink-muted">
      <span
        v-if="series"
        class="size-2.5 rounded-sm"
        :class="series === 'income' ? 'bg-income' : 'bg-expense'"
        aria-hidden="true"
      />
      {{ label }}
    </div>
    <div class="mt-2 text-[28px] leading-tight font-semibold tracking-tight text-ink">
      {{ formatMoney(value, 'auto') }}
    </div>
    <div class="mt-2 flex min-h-5 flex-wrap items-center gap-x-3 gap-y-1 text-xs">
      <span
        v-if="delta"
        class="inline-flex items-center gap-1 font-medium"
        :class="{
          'text-good-ink': delta.good === true,
          'text-bad-ink': delta.good === false,
          'text-ink-muted': delta.good === null,
        }"
      >
        <AppIcon
          :name="delta.direction === 'up' ? 'arrow-up' : delta.direction === 'down' ? 'arrow-down' : 'minus'"
          :size="14"
        />
        {{ delta.text }}
      </span>
      <span v-if="note" class="text-ink-muted">{{ note }}</span>
    </div>
  </div>
</template>
