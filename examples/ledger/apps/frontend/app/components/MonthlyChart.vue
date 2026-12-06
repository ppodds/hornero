<script setup lang="ts">
import type { MonthTotal } from '~/composables/useApi'

/**
 * Income against expense per month: grouped columns on one axis, a legend, values on the caps
 * of the latest month only, a per-month hover/focus tooltip, and a table view with every value.
 */
const props = defineProps<{ months: MonthTotal[]; loading?: boolean }>()

const view = ref<'chart' | 'table'>('chart')
const plot = ref<HTMLElement>()
const width = ref(640)

let observer: ResizeObserver | undefined
watch(
  plot,
  (element) => {
    observer?.disconnect()
    if (!element) return
    observer = new ResizeObserver(([entry]) => {
      if (entry) width.value = entry.contentRect.width
    })
    observer.observe(element)
  },
  { flush: 'post' },
)
onBeforeUnmount(() => observer?.disconnect())

// Geometry: the height includes the x-axis band, so the card never scrolls.
const TOP = 22
const PLOT_H = 190
const AXIS_H = 26
const LEFT = 56
const RIGHT = 8
const HEIGHT = TOP + PLOT_H + AXIS_H
const GAP = 2

const series = [
  { key: 'income', label: '收入', color: 'var(--color-income)' },
  { key: 'expense', label: '支出', color: 'var(--color-expense)' },
] as const

const ticks = computed(() =>
  niceTicks(Math.max(0, ...props.months.flatMap((m) => [m.income, m.expense]))),
)
const top = computed(() => ticks.value[ticks.value.length - 1] ?? 1)
const plotW = computed(() => Math.max(0, width.value - LEFT - RIGHT))
const band = computed(() => plotW.value / Math.max(1, props.months.length))
const barW = computed(() => Math.max(4, Math.min(24, (band.value * 0.56 - GAP) / 2)))
const y = (value: number) => TOP + PLOT_H - (value / top.value) * PLOT_H

const groups = computed(() =>
  props.months.map((month, index) => {
    const cx = LEFT + band.value * (index + 0.5)
    const newYear = index === 0 || month.month.endsWith('-01')
    return {
      month,
      index,
      cx,
      label: shortMonthLabel(month.month, newYear),
      bars: [
        { ...series[0], x: cx - GAP / 2 - barW.value, value: month.income },
        { ...series[1], x: cx + GAP / 2, value: month.expense },
      ],
    }
  }),
)

const hovered = ref<number | null>(null)
const active = computed(() => (hovered.value == null ? null : groups.value[hovered.value]))
const tooltipLeft = computed(() => {
  if (!active.value) return 0
  return Math.min(Math.max(active.value.cx, 90), width.value - 90)
})

function describe(month: MonthTotal): string {
  return `${monthLabel(month.month)}：收入 ${formatMoney(month.income)}，支出 ${formatMoney(month.expense)}，結餘 ${formatMoney(month.balance, 'auto')}`
}
</script>

<template>
  <section class="card flex min-w-0 flex-col p-5" aria-labelledby="monthly-title">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 id="monthly-title" class="text-base font-semibold text-ink">近 {{ months.length }} 個月收支</h2>
        <p class="text-xs text-ink-muted">每月收入與支出總額</p>
      </div>
      <div class="flex items-center gap-4">
        <ul class="flex items-center gap-3 text-xs text-ink-muted" aria-label="圖例">
          <li v-for="s in series" :key="s.key" class="flex items-center gap-1.5">
            <span class="size-2.5 rounded-[2px]" :style="{ backgroundColor: s.color }" />
            {{ s.label }}
          </li>
        </ul>
        <SegmentedControl
          v-model="view"
          label="顯示方式"
          :options="[
            { value: 'chart', label: '圖表' },
            { value: 'table', label: '表格' },
          ]"
        />
      </div>
    </header>

    <div
      v-if="view === 'chart'"
      ref="plot"
      class="relative mt-4 transition-opacity"
      :class="{ 'opacity-60': loading }"
      :style="{ height: `${HEIGHT}px` }"
    >
      <svg
        :width="width"
        :height="HEIGHT"
        role="img"
        :aria-label="`近 ${months.length} 個月收支長條圖，可切換為表格檢視`"
        class="block w-full overflow-visible"
        @pointerleave="hovered = null"
      >
        <!-- Gridlines and y ticks: solid hairlines, recessive. -->
        <g>
          <template v-for="tick in ticks" :key="tick">
            <line
              :x1="LEFT"
              :x2="LEFT + plotW"
              :y1="y(tick) + 0.5"
              :y2="y(tick) + 0.5"
              :stroke="tick === 0 ? 'var(--color-axis)' : 'var(--color-grid)'"
              stroke-width="1"
            />
            <text
              :x="LEFT - 8"
              :y="y(tick)"
              text-anchor="end"
              dominant-baseline="middle"
              class="fill-ink-muted text-[11px] tabular-nums"
            >
              {{ formatMoneyCompact(tick) }}
            </text>
          </template>
        </g>

        <g v-for="group in groups" :key="group.month.month">
          <!-- The hovered month's band: the hit target is the whole column of the plot. -->
          <rect
            v-if="hovered === group.index"
            :x="group.cx - band / 2 + 2"
            :y="TOP - 8"
            :width="Math.max(0, band - 4)"
            :height="PLOT_H + 8"
            rx="6"
            class="fill-slate-100"
          />
          <path
            v-for="bar in group.bars"
            :key="bar.key"
            :d="columnPath(bar.x, y(bar.value), y(0), barW)"
            :fill="bar.color"
          />
          <!-- Values on the caps of the latest month only. -->
          <template v-if="group.index === groups.length - 1">
            <text
              v-for="bar in group.bars.filter((b) => b.value > 0)"
              :key="`label-${bar.key}`"
              :x="bar.x + barW / 2"
              :y="y(bar.value) - 6"
              text-anchor="middle"
              class="fill-ink text-[11px] font-medium tabular-nums"
            >
              {{ formatMoneyCompact(bar.value) }}
            </text>
          </template>
          <text
            :x="group.cx"
            :y="TOP + PLOT_H + 18"
            text-anchor="middle"
            class="fill-ink-muted text-[11px]"
          >
            {{ group.label }}
          </text>
          <rect
            :x="group.cx - band / 2"
            :y="TOP - 8"
            :width="band"
            :height="PLOT_H + AXIS_H + 8"
            fill="transparent"
            tabindex="0"
            role="button"
            :aria-label="describe(group.month)"
            class="cursor-default outline-none"
            @pointerenter="hovered = group.index"
            @focus="hovered = group.index"
            @blur="hovered = null"
          />
        </g>
      </svg>

      <div
        v-if="active"
        class="pointer-events-none absolute z-10 w-44 -translate-x-1/2 rounded-lg bg-white px-3 py-2.5 text-xs shadow-lg ring-1 ring-black/10"
        :style="{ left: `${tooltipLeft}px`, top: '0px' }"
      >
        <div class="mb-1.5 text-ink-muted">{{ monthLabel(active.month.month) }}</div>
        <div v-for="bar in active.bars" :key="bar.key" class="flex items-center gap-2 py-0.5">
          <span class="h-0.5 w-3 rounded-full" :style="{ backgroundColor: bar.color }" />
          <span class="font-semibold text-ink tabular-nums">{{ formatMoney(bar.value) }}</span>
          <span class="ml-auto text-ink-muted">{{ bar.label }}</span>
        </div>
        <div class="mt-1.5 flex items-center gap-2 border-t border-slate-100 pt-1.5">
          <span class="w-3" />
          <span class="font-semibold text-ink tabular-nums">
            {{ formatMoney(active.month.balance, 'auto') }}
          </span>
          <span class="ml-auto text-ink-muted">結餘</span>
        </div>
      </div>
    </div>

    <div v-else class="mt-4 overflow-x-auto" :class="{ 'opacity-60': loading }">
      <table class="w-full text-sm">
        <thead>
          <tr class="border-b border-slate-200 text-left text-xs text-ink-muted">
            <th class="py-2 font-medium">月份</th>
            <th class="py-2 text-right font-medium">收入</th>
            <th class="py-2 text-right font-medium">支出</th>
            <th class="py-2 text-right font-medium">結餘</th>
            <th class="py-2 text-right font-medium">筆數</th>
          </tr>
        </thead>
        <tbody class="tabular-nums">
          <tr v-for="month in months" :key="month.month" class="border-b border-slate-100 last:border-0">
            <td class="py-2">{{ monthLabel(month.month) }}</td>
            <td class="py-2 text-right">{{ formatMoney(month.income) }}</td>
            <td class="py-2 text-right">{{ formatMoney(month.expense) }}</td>
            <td class="py-2 text-right" :class="month.balance < 0 ? 'text-bad-ink' : ''">
              {{ formatMoney(month.balance, 'auto') }}
            </td>
            <td class="py-2 text-right text-ink-muted">{{ month.count }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
