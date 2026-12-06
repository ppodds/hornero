<script setup lang="ts">
import type { Category, Transaction } from '~/composables/useApi'

/**
 * Transactions as rows, optionally under a heading per day. Clicking a row edits it. In a group
 * of several people, each row also says who paid, and the viewer's own share.
 */
const props = defineProps<{
  items: Transaction[]
  categories: Map<number, Category>
  grouped?: boolean
  /** Show edit and delete buttons on every row. */
  actions?: boolean
  /** The viewer: rows say who paid and the viewer's share. Leave out in a group of one. */
  me?: number
  /** Whether the viewer may change a row: rows they may not have no delete button. */
  canChange?: (item: Transaction) => boolean
}>()
const emit = defineEmits<{ edit: [Transaction]; remove: [Transaction] }>()

const days = computed(() => {
  if (!props.grouped) return [{ date: null, items: props.items }]
  const groups: { date: string | null; items: Transaction[] }[] = []
  for (const item of props.items) {
    const last = groups[groups.length - 1]
    if (last && last.date === item.date) last.items.push(item)
    else groups.push({ date: item.date, items: [item] })
  }
  return groups
})

function categoryOf(item: Transaction) {
  return props.categories.get(item.category_id)
}

function payerOf(item: Transaction) {
  return item.payer.id === props.me ? '我' : item.payer.display_name
}

/** The viewer's part of the transaction, in words. */
function myPart(item: Transaction) {
  const share = item.shares.find((s) => s.user.id === props.me)
  return share ? `我的份額 ${formatMoney(share.amount)}` : '我不分攤'
}
</script>

<template>
  <div>
    <section v-for="day in days" :key="day.date ?? 'all'">
      <h3
        v-if="day.date"
        class="sticky top-0 z-[1] border-b border-slate-100 bg-slate-50/95 px-5 py-1.5 text-xs font-medium text-ink-muted backdrop-blur"
      >
        {{ dayLabel(day.date) }}
      </h3>
      <ul class="divide-y divide-slate-100">
        <li
          v-for="item in day.items"
          :key="item.id"
          class="group flex items-center gap-3 px-5 py-3 transition hover:bg-slate-50"
        >
          <button
            type="button"
            class="flex min-w-0 flex-1 items-center gap-3 rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-blue-600"
            :aria-label="`編輯 ${categoryOf(item)?.name ?? ''} ${formatMoney(item.amount, item.kind)}`"
            @click="emit('edit', item)"
          >
            <CategoryIcon
              :icon="categoryOf(item)?.icon ?? '?'"
              :color="categoryOf(item)?.color ?? '#94a3b8'"
            />
            <span class="min-w-0 flex-1">
              <span class="block truncate text-sm font-medium text-ink">
                {{ categoryOf(item)?.name ?? `分類 #${item.category_id}` }}
              </span>
              <span class="block truncate text-xs text-ink-muted">
                {{
                  [
                    grouped ? '' : dayLabel(item.date),
                    me == null ? '' : `${payerOf(item)}${item.kind === 'income' ? '收款' : '付款'}`,
                    item.note,
                  ]
                    .filter(Boolean)
                    .join(' · ')
                }}
              </span>
            </span>
            <span class="text-right whitespace-nowrap">
              <span
                class="block text-sm font-semibold tabular-nums"
                :class="item.kind === 'income' ? 'text-income-ink' : 'text-ink'"
              >
                {{ formatMoney(item.amount, item.kind) }}
              </span>
              <span v-if="me != null" class="block text-xs text-ink-muted tabular-nums">{{ myPart(item) }}</span>
            </span>
          </button>
          <div
            v-if="actions"
            class="flex shrink-0 gap-0.5 opacity-100 transition sm:opacity-0 sm:group-focus-within:opacity-100 sm:group-hover:opacity-100"
          >
            <button type="button" class="btn-icon" aria-label="編輯" @click="emit('edit', item)">
              <AppIcon name="pencil" :size="18" />
            </button>
            <button
              v-if="!canChange || canChange(item)"
              type="button"
              class="btn-icon-danger"
              aria-label="刪除"
              @click="emit('remove', item)"
            >
              <AppIcon name="trash" :size="18" />
            </button>
          </div>
        </li>
      </ul>
    </section>
  </div>
</template>
