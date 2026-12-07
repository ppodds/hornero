<script setup lang="ts">
import type { Transaction } from '~/composables/useApi'

/**
 * A group's month at a glance. The month switcher at the top scopes everything below it: the
 * headline numbers, both category breakdowns, the trend ending at that month, and the recent
 * list. The numbers are the group's: what the trip cost, not what any one member spent.
 */
const route = useRoute()
const router = useRouter()
const api = useApi()
const groupId = useGroupId() as ComputedRef<number>
const { group, members, me } = useGroup(groupId)
const { byId } = useCategories(groupId)
const { data: groups } = useGroups()
const myBalance = computed(() => groups.value.find((g) => g.id === groupId.value)?.my_balance ?? 0)
const shared = computed(() => members.value.length > 1)
const key = (name: string) => () => `dashboard-${name}-${groupId.value}`

const month = ref(isMonth(route.query.month) ? route.query.month : currentMonth())
watch(month, (value) => {
  router.replace({ query: value === currentMonth() ? {} : { month: value } })
})
const range = computed(() => monthRange(month.value))
const TREND_MONTHS = 6

const summary = useAsyncData(
  key('summary'),
  () => api.reports.summary(groupId.value, range.value.from, range.value.to),
  { watch: [month] },
)
const previous = useAsyncData(
  key('previous'),
  () => {
    const last = monthRange(shiftMonth(month.value, -1))
    return api.reports.summary(groupId.value, last.from, last.to)
  },
  { watch: [month] },
)
const monthly = useAsyncData(
  key('monthly'),
  () => api.reports.monthly(groupId.value, shiftMonth(month.value, 1 - TREND_MONTHS), month.value),
  { watch: [month], default: () => [] },
)
const expenses = useAsyncData(
  key('expenses'),
  () => api.reports.byCategory(groupId.value, range.value.from, range.value.to, 'expense'),
  { watch: [month], default: () => [] },
)
const incomes = useAsyncData(
  key('incomes'),
  () => api.reports.byCategory(groupId.value, range.value.from, range.value.to, 'income'),
  { watch: [month], default: () => [] },
)
const recent = useAsyncData(
  key('recent'),
  () => api.transactions.list(groupId.value, { from: range.value.from, to: range.value.to, per_page: 6 }),
  { watch: [month] },
)

const error = computed(() => summary.error.value ?? monthly.error.value ?? recent.error.value)
const refreshAll = () => refreshNuxtData()

const modalOpen = ref(false)
const editing = ref<Transaction | null>(null)
const defaultDate = computed(() => (month.value === currentMonth() ? today() : range.value.from))

function openNew() {
  editing.value = null
  modalOpen.value = true
}

function openEdit(transaction: Transaction) {
  editing.value = transaction
  modalOpen.value = true
}
</script>

<template>
  <div>
    <header class="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div>
        <h1 class="text-2xl font-semibold tracking-tight text-ink">{{ group?.name ?? '總覽' }}</h1>
        <p class="mt-1 text-sm text-ink-muted">{{ monthLabel(month) }}的收支狀況</p>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <MonthSwitcher v-model="month" />
        <button type="button" class="btn-primary" @click="openNew">
          <AppIcon name="plus" :size="18" />
          新增紀錄
        </button>
      </div>
    </header>

    <LoadError :error="error" @retry="refreshAll" />

    <NuxtLink
      v-if="shared"
      :to="`/groups/${groupId}/settle`"
      class="card mb-4 flex items-center gap-3 px-5 py-3 text-sm transition hover:ring-slate-300"
    >
      <AppIcon name="settle" :size="18" class="text-slate-500" />
      <span class="font-medium tabular-nums"><BalanceText :cents="myBalance" /></span>
      <span class="ml-auto inline-flex items-center gap-0.5 font-medium text-blue-700">
        查看結算
        <AppIcon name="chevron-right" :size="16" />
      </span>
    </NuxtLink>

    <div class="grid gap-4 sm:grid-cols-3">
      <StatTile
        label="收入"
        series="income"
        good-when="up"
        :value="summary.data.value?.income ?? 0"
        :previous="previous.data.value?.income"
      />
      <StatTile
        label="支出"
        series="expense"
        good-when="down"
        :value="summary.data.value?.expense ?? 0"
        :previous="previous.data.value?.expense"
      />
      <StatTile
        label="結餘"
        good-when="up"
        :value="summary.data.value?.balance ?? 0"
        :previous="previous.data.value?.balance"
        :note="`共 ${summary.data.value?.count ?? 0} 筆紀錄`"
      />
    </div>

    <div class="mt-4 grid gap-4 lg:grid-cols-5">
      <MonthlyChart
        class="lg:col-span-3"
        :months="monthly.data.value"
        :loading="monthly.status.value === 'pending'"
      />
      <CategoryBreakdown
        class="lg:col-span-2"
        :group-id="groupId"
        title="支出分類"
        kind="expense"
        :items="expenses.data.value"
        :loading="expenses.status.value === 'pending'"
        :from="range.from"
        :to="range.to"
      />
    </div>

    <div class="mt-4 grid gap-4 lg:grid-cols-5">
      <section class="card flex min-w-0 flex-col overflow-hidden lg:col-span-3" aria-labelledby="recent-title">
        <header class="flex items-center justify-between px-5 pt-5 pb-3">
          <div>
            <h2 id="recent-title" class="text-base font-semibold text-ink">最近紀錄</h2>
            <p class="text-xs text-ink-muted">{{ monthLabel(month) }}，最新的在前</p>
          </div>
          <NuxtLink
            :to="{ path: `/groups/${groupId}/transactions`, query: { from: range.from, to: range.to } }"
            class="inline-flex items-center gap-0.5 text-sm font-medium text-blue-700 hover:underline"
          >
            查看全部 {{ recent.data.value?.total ?? 0 }} 筆
            <AppIcon name="chevron-right" :size="16" />
          </NuxtLink>
        </header>
        <TransactionList
          v-if="recent.data.value?.items.length"
          :items="recent.data.value.items"
          :categories="byId"
          :me="shared ? me : undefined"
          class="border-t border-slate-100"
          @edit="openEdit"
        />
        <div v-else class="flex flex-1 flex-col items-center justify-center gap-3 px-5 pt-4 pb-8 text-center">
          <p class="text-sm text-ink-muted">這個月還沒有任何紀錄</p>
          <button type="button" class="btn-secondary" @click="openNew">
            <AppIcon name="plus" :size="16" />
            記下第一筆
          </button>
        </div>
      </section>
      <CategoryBreakdown
        class="lg:col-span-2"
        :group-id="groupId"
        title="收入分類"
        kind="income"
        :items="incomes.data.value"
        :loading="incomes.status.value === 'pending'"
        :from="range.from"
        :to="range.to"
      />
    </div>

    <TransactionFormModal
      v-if="group"
      :open="modalOpen"
      :group="group"
      :transaction="editing"
      :default-date="defaultDate"
      @close="modalOpen = false"
      @saved="refreshAll"
    />
  </div>
</template>
