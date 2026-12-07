<script setup lang="ts">
import type { CategoryTotal, Kind } from '~/composables/useApi'

/**
 * One side of the ledger split by category: ranked horizontal bars in one hue (the kind's), one
 * per category, largest first. Names and icons carry identity; each bar ends in one number, the
 * amount. Share and count are in the tooltip and the table view. Past six rows the tail folds
 * into "其他".
 */
const props = defineProps<{
  groupId: number
  title: string
  kind: Kind
  items: CategoryTotal[]
  loading?: boolean
  /** The period, for the links to the matching transactions. */
  from: string
  to: string
}>()

const MAX_ROWS = 6
const NuxtLink = resolveComponent('NuxtLink')
const view = ref<'chart' | 'table'>('chart')

interface Row {
  key: string
  name: string
  icon: string
  color: string
  total: number
  count: number
  share: number
  categoryId?: number
}

const rows = computed<Row[]>(() => {
  const all: Row[] = props.items.map((item) => ({
    key: String(item.category.id),
    name: item.category.name,
    icon: item.category.icon,
    color: item.category.color,
    total: item.total,
    count: item.count,
    share: item.share,
    categoryId: item.category.id,
  }))
  if (all.length <= MAX_ROWS) return all
  const head = all.slice(0, MAX_ROWS - 1)
  const tail = all.slice(MAX_ROWS - 1)
  return [
    ...head,
    {
      key: 'other',
      name: `其他 ${tail.length} 類`,
      icon: '⋯',
      color: '#94a3b8',
      total: tail.reduce((sum, row) => sum + row.total, 0),
      count: tail.reduce((sum, row) => sum + row.count, 0),
      share: tail.reduce((sum, row) => sum + row.share, 0),
    },
  ]
})

const max = computed(() => Math.max(1, ...rows.value.map((row) => row.total)))
const total = computed(() => props.items.reduce((sum, item) => sum + item.total, 0))
const barColor = computed(() => (props.kind === 'income' ? 'bg-income' : 'bg-expense'))
const kindLabel = computed(() => (props.kind === 'income' ? '收入' : '支出'))

function link(row: Row) {
  return {
    path: `/groups/${props.groupId}/transactions`,
    query: { category_id: row.categoryId, from: props.from, to: props.to },
  }
}
</script>

<template>
  <section class="card flex min-w-0 flex-col p-5" :aria-label="title">
    <header class="flex items-start justify-between gap-3">
      <div>
        <h2 class="text-base font-semibold text-ink">{{ title }}</h2>
        <p class="text-xs text-ink-muted">
          共 {{ formatMoney(total) }}，依金額排序
        </p>
      </div>
      <SegmentedControl
        v-model="view"
        :label="`${title}顯示方式`"
        :options="[
          { value: 'chart', label: '圖表' },
          { value: 'table', label: '表格' },
        ]"
      />
    </header>

    <div class="mt-4 flex-1 transition-opacity" :class="{ 'opacity-60': loading }">
      <p
        v-if="rows.length === 0"
        class="grid h-full min-h-32 place-items-center rounded-xl border border-dashed border-slate-200 text-sm text-ink-muted"
      >
        這段期間沒有{{ kindLabel }}紀錄
      </p>

      <ul v-else-if="view === 'chart'" class="space-y-1">
        <li v-for="row in rows" :key="row.key" class="group relative">
          <component
            :is="row.categoryId ? NuxtLink : 'div'"
            v-bind="row.categoryId ? { to: link(row) } : { tabindex: 0 }"
            class="grid grid-cols-[minmax(0,7.5rem)_minmax(0,1fr)] items-center gap-3 rounded-lg px-1.5 py-1.5 outline-none hover:bg-slate-50 focus-visible:bg-slate-50 focus-visible:ring-2 focus-visible:ring-blue-600"
            :aria-label="`${row.name}：${formatMoney(row.total)}，占${kindLabel} ${formatShare(row.share)}，${row.count} 筆`"
          >
            <span class="flex min-w-0 items-center gap-2">
              <CategoryIcon :icon="row.icon" :color="row.color" size="sm" />
              <span class="truncate text-sm text-ink">{{ row.name }}</span>
            </span>
            <span class="flex min-w-0 items-center gap-2">
              <span
                class="h-3.5 shrink-0 rounded-r-[4px]"
                :class="barColor"
                :style="{ width: `calc((100% - 6rem) * ${row.total / max})`, minWidth: '2px' }"
              />
              <span class="text-sm font-medium whitespace-nowrap text-ink tabular-nums">
                {{ formatMoney(row.total) }}
              </span>
            </span>
          </component>
          <div
            class="pointer-events-none absolute right-2 bottom-full z-10 mb-1 hidden rounded-lg bg-white px-3 py-2 text-xs shadow-lg ring-1 ring-black/10 group-focus-within:block group-hover:block"
          >
            <span class="font-semibold text-ink">{{ formatShare(row.share) }}</span>
            <span class="text-ink-muted"> 占{{ kindLabel }}・{{ row.count }} 筆</span>
          </div>
        </li>
      </ul>

      <table v-else class="w-full text-sm">
        <thead>
          <tr class="border-b border-slate-200 text-left text-xs text-ink-muted">
            <th class="py-2 font-medium">分類</th>
            <th class="py-2 text-right font-medium">金額</th>
            <th class="py-2 text-right font-medium">占比</th>
            <th class="py-2 text-right font-medium">筆數</th>
          </tr>
        </thead>
        <tbody class="tabular-nums">
          <tr
            v-for="item in items"
            :key="item.category.id"
            class="border-b border-slate-100 last:border-0"
          >
            <td class="py-2">{{ item.category.icon }} {{ item.category.name }}</td>
            <td class="py-2 text-right">{{ formatMoney(item.total) }}</td>
            <td class="py-2 text-right">{{ formatShare(item.share) }}</td>
            <td class="py-2 text-right text-ink-muted">{{ item.count }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
