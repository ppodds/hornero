<script setup lang="ts">
import { asApiError } from '~/composables/useApi'
import type { Kind, Transaction, TransactionQuery } from '~/composables/useApi'

/**
 * Every transaction, filtered, sorted and paged by the API. The filters live in the URL, so a
 * filtered list can be bookmarked, and the dashboard links straight into one.
 */
type RangePreset = 'month' | 'last-month' | 'year' | 'all' | 'custom'
type Sort = NonNullable<TransactionQuery['sort']>

const route = useRoute()
const router = useRouter()
const api = useApi()
const toast = useToast()
const groupId = useGroupId() as ComputedRef<number>
const { group, members, me, isOwner, memberIds } = useGroup(groupId)

/** What the API lets the viewer change: their own records, or any as the owner; none of a former member's. */
function canChange(item: Transaction) {
  const involved = [item.payer.id, ...item.shares.map((share) => share.user.id)]
  return (item.created_by.id === me.value || isOwner.value) && involved.every((id) => memberIds.value.has(id))
}
const { categories, byId, ofKind } = useCategories(groupId)

const text = (value: unknown) => (typeof value === 'string' ? value : '')
const isDate = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value)

/** The preset a from/to pair matches, so `?from=..&to=..` of this month reads as "本月". */
function presetOf(from: string, to: string): RangePreset {
  for (const preset of ['month', 'last-month', 'year'] as const) {
    const range = presetRange(preset)
    if (range.from === from && range.to === to) return preset
  }
  return 'custom'
}

const initialFrom = text(route.query.from)
const initialTo = text(route.query.to)
const filters = reactive({
  range: (route.query.range === 'all'
    ? 'all'
    : initialFrom || initialTo
      ? presetOf(initialFrom, initialTo)
      : 'month') as RangePreset,
  from: isDate(initialFrom) ? initialFrom : presetRange('month').from,
  to: isDate(initialTo) ? initialTo : presetRange('month').to,
  kind: (['income', 'expense'].includes(text(route.query.kind)) ? route.query.kind : 'all') as
    | Kind
    | 'all',
  category: text(route.query.category_id),
  q: text(route.query.q),
  sort: (['date', '-date', 'amount', '-amount'].includes(text(route.query.sort))
    ? route.query.sort
    : '-date') as Sort,
  page: Math.max(1, Number(route.query.page) || 1),
  perPage: [10, 20, 50, 100].includes(Number(route.query.per_page)) ? Number(route.query.per_page) : 20,
})

// Picking a preset fills in its dates; "自訂" keeps the current ones for editing.
watch(
  () => filters.range,
  (range) => {
    if (range === 'month' || range === 'last-month' || range === 'year') {
      Object.assign(filters, presetRange(range))
    }
  },
)

// The search box waits for a pause in typing.
const search = ref(filters.q)
let searchTimer: ReturnType<typeof setTimeout> | undefined
watch(search, (value) => {
  clearTimeout(searchTimer)
  searchTimer = setTimeout(() => (filters.q = value.trim()), 300)
})

// A category of the other kind would match nothing.
const categoryChoices = computed(() =>
  filters.kind === 'all' ? categories.value : ofKind(filters.kind),
)
watch(
  () => filters.kind,
  (kind) => {
    const selected = byId.value.get(Number(filters.category))
    if (kind !== 'all' && selected && selected.kind !== kind) filters.category = ''
  },
)

// Any change but the page itself goes back to the first page.
watch(
  () => [filters.range, filters.from, filters.to, filters.kind, filters.category, filters.q, filters.sort, filters.perPage],
  () => (filters.page = 1),
)

const query = computed<TransactionQuery>(() => {
  const ranged = filters.range !== 'all'
  return {
    from: ranged && filters.from ? filters.from : undefined,
    to: ranged && filters.to ? filters.to : undefined,
    kind: filters.kind === 'all' ? undefined : filters.kind,
    category_id: filters.category ? Number(filters.category) : undefined,
    q: filters.q || undefined,
    sort: filters.sort,
    page: filters.page,
    per_page: filters.perPage,
  }
})

// The URL mirrors the filters, leaving the defaults out.
watch(query, (value) => {
  router.replace({
    query: {
      range: filters.range === 'all' ? 'all' : undefined,
      from: value.from,
      to: value.to,
      kind: value.kind,
      category_id: value.category_id,
      q: value.q,
      sort: value.sort === '-date' ? undefined : value.sort,
      page: value.page === 1 ? undefined : value.page,
      per_page: value.per_page === 20 ? undefined : value.per_page,
    },
  })
})

const invalidRange = computed(
  () => filters.range === 'custom' && !!filters.from && !!filters.to && filters.to < filters.from,
)

const list = useAsyncData(
  () => `transactions-${groupId.value}`,
  () => {
    if (invalidRange.value) return Promise.resolve(null)
    return api.transactions.list(groupId.value, query.value)
  },
  { watch: [query] },
)
const page = computed(() => list.data.value)
const loading = computed(() => list.status.value === 'pending')

const filtered = computed(
  () =>
    filters.range !== 'month' || filters.kind !== 'all' || !!filters.category || !!filters.q,
)

function clearFilters() {
  Object.assign(filters, { range: 'month', ...presetRange('month'), kind: 'all', category: '', q: '' })
  search.value = ''
}

// Creating and editing.
const modalOpen = ref(false)
const editing = ref<Transaction | null>(null)

function openNew() {
  editing.value = null
  modalOpen.value = true
}

function openEdit(transaction: Transaction) {
  editing.value = transaction
  modalOpen.value = true
}

// Deleting, after a confirmation.
const deleting = ref<Transaction | null>(null)
const deletingBusy = ref(false)

async function confirmDelete() {
  if (!deleting.value) return
  deletingBusy.value = true
  try {
    await api.transactions.remove(groupId.value, deleting.value.id)
    toast.success('已刪除紀錄')
    deleting.value = null
    // The last row of a later page: step back instead of showing an empty page.
    if (page.value && page.value.items.length === 1 && filters.page > 1) filters.page -= 1
    else await list.refresh()
  } catch (err) {
    const status = asApiError(err)?.status
    toast.error(
      status === 403
        ? '只有記錄者或群組擁有者可以刪除這筆紀錄'
        : status === 409
          ? '這筆紀錄牽涉到已離開群組的成員，無法刪除'
          : errorMessage(err, '刪除失敗，請稍後再試'),
    )
    deleting.value = null
  } finally {
    deletingBusy.value = false
  }
}

const deleteMessage = computed(() => {
  const target = deleting.value
  if (!target) return ''
  const category = byId.value.get(target.category_id)?.name ?? ''
  return `要刪除 ${dayLabel(target.date)} 的「${category}」${formatMoney(target.amount, target.kind)} 嗎？這個動作無法復原。`
})
</script>

<template>
  <div>
    <header class="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div>
        <h1 class="text-2xl font-semibold tracking-tight text-ink">收支紀錄</h1>
        <p class="mt-1 text-sm text-ink-muted">篩選、搜尋與編輯每一筆紀錄</p>
      </div>
      <button type="button" class="btn-primary" @click="openNew">
        <AppIcon name="plus" :size="18" />
        新增紀錄
      </button>
    </header>

    <!-- One row of filters above the list they scope; the date range first. -->
    <div class="card mb-4 flex flex-wrap items-end gap-3 p-4">
      <div>
        <label for="filter-range" class="field-label">期間</label>
        <select id="filter-range" v-model="filters.range" class="input h-9 w-28">
          <option value="month">本月</option>
          <option value="last-month">上月</option>
          <option value="year">今年</option>
          <option value="all">全部</option>
          <option value="custom">自訂…</option>
        </select>
      </div>
      <template v-if="filters.range === 'custom'">
        <div>
          <label for="filter-from" class="field-label">從</label>
          <input id="filter-from" v-model="filters.from" type="date" class="input h-9 w-38">
        </div>
        <div>
          <label for="filter-to" class="field-label">到</label>
          <input
            id="filter-to"
            v-model="filters.to"
            type="date"
            class="input h-9 w-38"
            :aria-invalid="invalidRange"
          >
        </div>
      </template>
      <div>
        <span class="field-label">類型</span>
        <SegmentedControl
          v-model="filters.kind"
          class="h-9"
          label="類型"
          :options="[
            { value: 'all', label: '全部' },
            { value: 'expense', label: '支出' },
            { value: 'income', label: '收入' },
          ]"
        />
      </div>
      <div>
        <label for="filter-category" class="field-label">分類</label>
        <select id="filter-category" v-model="filters.category" class="input h-9 w-36">
          <option value="">全部分類</option>
          <option v-for="category in categoryChoices" :key="category.id" :value="String(category.id)">
            {{ category.icon }} {{ category.name }}
          </option>
        </select>
      </div>
      <div class="min-w-48 flex-1">
        <label for="filter-q" class="field-label">搜尋備註</label>
        <div class="relative">
          <AppIcon name="search" :size="16" class="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-slate-400" />
          <input
            id="filter-q"
            v-model="search"
            type="search"
            maxlength="100"
            placeholder="輸入關鍵字"
            class="input h-9 pl-9!"
          >
        </div>
      </div>
      <div>
        <label for="filter-sort" class="field-label">排序</label>
        <select id="filter-sort" v-model="filters.sort" class="input h-9 w-32">
          <option value="-date">日期（新→舊）</option>
          <option value="date">日期（舊→新）</option>
          <option value="-amount">金額（高→低）</option>
          <option value="amount">金額（低→高）</option>
        </select>
      </div>
    </div>

    <p v-if="invalidRange" class="mb-4 text-sm text-bad-ink">結束日期不能早於開始日期。</p>
    <LoadError :error="list.error.value" @retry="list.refresh()" />

    <section class="card overflow-hidden" aria-label="紀錄列表">
      <div class="flex items-center justify-between border-b border-slate-100 px-5 py-3 text-sm">
        <!-- A live region: screen readers hear the new count when a filter changes. -->
        <span class="text-ink-muted" role="status">
          共 <span class="font-semibold text-ink tabular-nums">{{ page?.total ?? 0 }}</span> 筆
        </span>
        <button v-if="filtered" type="button" class="text-sm font-medium text-blue-700 hover:underline" @click="clearFilters">
          清除篩選
        </button>
      </div>

      <div class="transition-opacity" :class="{ 'opacity-60': loading }">
        <TransactionList
          v-if="page?.items.length"
          :items="page.items"
          :categories="byId"
          :grouped="filters.sort === '-date' || filters.sort === 'date'"
          :me="members.length > 1 ? me : undefined"
          :can-change="canChange"
          actions
          @edit="openEdit"
          @remove="deleting = $event"
        />
        <div v-else-if="!loading" class="flex flex-col items-center gap-3 px-5 py-14 text-center">
          <p class="text-sm text-ink-muted">
            {{ filtered ? '沒有符合條件的紀錄' : '這個月還沒有任何紀錄' }}
          </p>
          <button v-if="filtered" type="button" class="btn-secondary" @click="clearFilters">清除篩選</button>
          <button v-else type="button" class="btn-secondary" @click="openNew">
            <AppIcon name="plus" :size="16" />
            記下第一筆
          </button>
        </div>
        <div v-else class="h-40" />
      </div>

      <nav
        v-if="page && page.total_pages > 1"
        class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-100 px-5 py-3 text-sm"
        aria-label="分頁"
      >
        <label class="flex items-center gap-2 text-ink-muted">
          每頁
          <select v-model.number="filters.perPage" class="input w-20 py-1!">
            <option :value="10">10</option>
            <option :value="20">20</option>
            <option :value="50">50</option>
            <option :value="100">100</option>
          </select>
          筆
        </label>
        <div class="flex items-center gap-2">
          <button
            type="button"
            class="btn-secondary px-2.5!"
            :disabled="filters.page <= 1"
            aria-label="上一頁"
            @click="filters.page -= 1"
          >
            <AppIcon name="chevron-left" :size="16" />
          </button>
          <span class="tabular-nums text-ink-muted">
            第 <span class="font-semibold text-ink">{{ page.page }}</span> / {{ page.total_pages }} 頁
          </span>
          <button
            type="button"
            class="btn-secondary px-2.5!"
            :disabled="filters.page >= page.total_pages"
            aria-label="下一頁"
            @click="filters.page += 1"
          >
            <AppIcon name="chevron-right" :size="16" />
          </button>
        </div>
      </nav>
    </section>

    <TransactionFormModal
      v-if="group"
      :open="modalOpen"
      :group="group"
      :transaction="editing"
      @close="modalOpen = false"
      @saved="list.refresh()"
    />
    <ConfirmDialog
      :open="!!deleting"
      title="刪除紀錄"
      :message="deleteMessage"
      :busy="deletingBusy"
      @close="deleting = null"
      @confirm="confirmDelete"
    />
  </div>
</template>
