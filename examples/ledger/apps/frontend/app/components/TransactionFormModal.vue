<script setup lang="ts">
import { ApiError } from '~/composables/useApi'
import type { Group, Kind, Transaction } from '~/composables/useApi'

/**
 * Records a new transaction, or edits (and deletes) an existing one: what it was, who paid, and
 * how the group shares it. Only whoever recorded a transaction, or the group's owner, may change
 * it; and nobody may once someone it involves has left the group. The API enforces both: the
 * form only says so up front.
 */
const props = defineProps<{
  open: boolean
  group: Group
  transaction?: Transaction | null
  defaultDate?: string
}>()
const emit = defineEmits<{ close: []; saved: [] }>()

const api = useApi()
const toast = useToast()
const { user } = useAuth()
const { ofKind, byId, refresh: refreshCategories } = useCategories(() => props.group.id)

const people = computed(() => props.group.members.map((member) => member.user))
const memberIds = computed(() => new Set(people.value.map((person) => person.id)))

const kind = ref<Kind>('expense')
const amount = ref('')
const categoryId = ref<number | null>(null)
const date = ref(today())
const note = ref('')
const payerId = ref<number | null>(null)
const draft = ref<SplitDraft>(defaultDraft([]))
const errors = ref<Record<string, string>>({})
const tried = ref(false)
const saving = ref(false)
const confirmingDelete = ref(false)
const formId = useId()

const editing = computed(() => !!props.transaction)
const choices = computed(() => ofKind(kind.value))
const cents = computed(() => parseAmount(amount.value))

/** Why the transaction cannot be changed, if it cannot. */
const locked = computed(() => {
  const existing = props.transaction
  if (!existing) return ''
  const involved = [existing.payer.id, ...existing.shares.map((share) => share.user.id)]
  if (involved.some((id) => !memberIds.value.has(id))) {
    return '這筆紀錄牽涉到已離開群組的成員，無法再修改或刪除。'
  }
  if (existing.created_by.id !== user.value?.id && props.group.my_role !== 'owner') {
    return `只有記錄者（${existing.created_by.display_name}）或群組擁有者可以修改這筆紀錄。`
  }
  return ''
})

watch(
  () => props.open,
  (open) => {
    if (!open) return
    errors.value = {}
    tried.value = false
    confirmingDelete.value = false
    const existing = props.transaction
    const ids = people.value.map((person) => person.id)
    kind.value = existing?.kind ?? 'expense'
    amount.value = existing ? centsToInput(existing.amount) : ''
    categoryId.value = existing?.category_id ?? null
    date.value = existing?.date ?? props.defaultDate ?? today()
    note.value = existing?.note ?? ''
    payerId.value = existing?.payer.id ?? user.value?.id ?? ids[0] ?? null
    draft.value = existing ? draftOf(existing, ids) : defaultDraft(ids)
  },
  { immediate: true },
)

// The kind comes from the category: switching sides drops a category of the other side.
watch(kind, (next) => {
  if (categoryId.value != null && byId.value.get(categoryId.value)?.kind !== next) {
    categoryId.value = null
  }
})

const parts = computed(() => draftParts(draft.value, people.value.map((person) => person.id)))

function validate(): boolean {
  const found: Record<string, string> = {}
  if (cents.value == null) found.amount = '請輸入大於 0 的金額，最多兩位小數'
  else if (cents.value > 100_000_000_000) found.amount = '金額不可超過 10 億'
  if (categoryId.value == null) found.category_id = '請選擇分類'
  if (!date.value) found.date = '請選擇日期'
  if (note.value.length > 200) found.note = '備註最多 200 字'
  if (payerId.value == null) found.payer_id = '請選擇付款人'
  if (cents.value != null && !split(cents.value, draft.value.method, parts.value).ok) {
    found.split = '分攤方式有誤，請檢查上方的提示'
  }
  errors.value = found
  return Object.keys(found).length === 0
}

/** The API's field errors are in English; these say the same for each field. */
const fieldMessages: Record<string, string> = {
  amount: '金額需介於 0.01 與 10 億之間',
  category_id: '這個分類已不存在，請重新選擇',
  date: '日期格式不正確',
  note: '備註最多 200 字',
  payer_id: '付款人已不是群組成員，請重新選擇',
  split: '分攤方式有誤，請檢查上方的提示',
}

async function submit() {
  tried.value = true
  if (locked.value || !validate() || cents.value == null || categoryId.value == null || payerId.value == null) return
  saving.value = true
  const body = {
    category_id: categoryId.value,
    amount: cents.value,
    date: date.value,
    note: note.value,
    payer_id: payerId.value,
    split: splitInput(draft.value.method, parts.value),
  }
  try {
    if (props.transaction) {
      await api.transactions.update(props.group.id, props.transaction.id, body)
      toast.success('已更新紀錄')
    } else {
      await api.transactions.create(props.group.id, body)
      toast.success('已新增紀錄')
    }
    emit('saved')
    emit('close')
  } catch (err) {
    if (err instanceof ApiError && err.status === 422 && Object.keys(err.fieldErrors).length) {
      const fields = err.fieldErrors
      // A split's own problems (`split.participants[1].user_id`) are shown as the split's.
      errors.value = Object.fromEntries(
        Object.entries(fields).map(([path, message]) => {
          const field = path.startsWith('split') ? 'split' : path
          return [field, fieldMessages[field] ?? message]
        }),
      )
      if (fields.category_id) {
        categoryId.value = null
        await refreshCategories()
      }
    } else if (err instanceof ApiError && err.status === 404) {
      toast.error('這筆紀錄已經被刪除了')
      emit('saved')
      emit('close')
    } else if (err instanceof ApiError && (err.status === 403 || err.status === 409)) {
      // Someone left the group, or the roles changed, since the page was loaded.
      toast.error(err.status === 403 ? '你沒有權限修改這筆紀錄' : '這筆紀錄牽涉到已離開群組的成員，無法修改')
      emit('saved')
    } else {
      toast.error(errorMessage(err, '儲存失敗，請稍後再試'))
    }
  } finally {
    saving.value = false
  }
}

async function remove() {
  if (!props.transaction || locked.value) return
  if (!confirmingDelete.value) {
    confirmingDelete.value = true
    return
  }
  saving.value = true
  try {
    await api.transactions.remove(props.group.id, props.transaction.id)
    toast.success('已刪除紀錄')
    emit('saved')
    emit('close')
  } catch (err) {
    toast.error(errorMessage(err, '刪除失敗，請稍後再試'))
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <AppModal :open="open" :title="editing ? (locked ? '紀錄內容' : '編輯紀錄') : '新增紀錄'" @close="emit('close')">
    <p v-if="locked" class="mb-4 rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900 ring-1 ring-amber-200">
      {{ locked }}
    </p>
    <form :id="formId" novalidate @submit.prevent="submit">
      <fieldset :disabled="!!locked" class="space-y-5">
        <SegmentedControl
          v-model="kind"
          label="類型"
          :options="[
            { value: 'expense', label: '支出' },
            { value: 'income', label: '收入' },
          ]"
        />

        <div>
          <label :for="`${formId}-amount`" class="field-label">金額</label>
          <div class="relative">
            <span class="pointer-events-none absolute inset-y-0 left-3 grid place-items-center text-lg text-slate-400">$</span>
            <input
              :id="`${formId}-amount`"
              v-model="amount"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              placeholder="0"
              autofocus
              class="input py-2.5! pl-8! text-xl! font-semibold tabular-nums"
              :aria-invalid="!!errors.amount"
              :aria-describedby="errors.amount ? `${formId}-amount-error` : undefined"
            >
          </div>
          <p v-if="errors.amount" :id="`${formId}-amount-error`" class="field-error">{{ errors.amount }}</p>
        </div>

        <fieldset>
          <legend class="field-label">分類</legend>
          <div v-if="choices.length" class="grid grid-cols-3 gap-2 sm:grid-cols-4">
            <button
              v-for="category in choices"
              :key="category.id"
              type="button"
              class="flex flex-col items-center gap-1 rounded-xl px-1 py-2 text-xs transition outline-none focus-visible:ring-2 focus-visible:ring-blue-600"
              :class="
                categoryId === category.id
                  ? 'bg-slate-900 text-white'
                  : 'bg-slate-50 text-slate-700 hover:bg-slate-100'
              "
              :aria-pressed="categoryId === category.id"
              @click="categoryId = category.id"
            >
              <span class="text-xl" aria-hidden="true">{{ category.icon }}</span>
              <span class="w-full truncate text-center">{{ category.name }}</span>
            </button>
          </div>
          <p v-else class="rounded-lg bg-slate-50 px-3 py-4 text-center text-sm text-ink-muted">
            還沒有{{ kind === 'income' ? '收入' : '支出' }}分類，
            <NuxtLink
              :to="`/groups/${group.id}/categories`"
              class="font-medium text-blue-700 hover:underline"
              @click="emit('close')"
            >
              先去新增一個
            </NuxtLink>
          </p>
          <p v-if="errors.category_id" class="field-error">{{ errors.category_id }}</p>
        </fieldset>

        <div class="grid gap-4 sm:grid-cols-[10rem_1fr]">
          <div>
            <label :for="`${formId}-date`" class="field-label">日期</label>
            <input
              :id="`${formId}-date`"
              v-model="date"
              type="date"
              class="input"
              :aria-invalid="!!errors.date"
            >
            <p v-if="errors.date" class="field-error">{{ errors.date }}</p>
          </div>
          <div>
            <label :for="`${formId}-note`" class="field-label">
              備註 <span class="font-normal text-slate-400">（選填）</span>
            </label>
            <input
              :id="`${formId}-note`"
              v-model="note"
              type="text"
              maxlength="200"
              placeholder="例如：午餐、捷運"
              class="input"
              :aria-invalid="!!errors.note"
            >
            <p v-if="errors.note" class="field-error">{{ errors.note }}</p>
          </div>
        </div>

        <div v-if="people.length > 1 || locked">
          <label :for="`${formId}-payer`" class="field-label">
            {{ kind === 'income' ? '收款人' : '付款人' }}
          </label>
          <select
            :id="`${formId}-payer`"
            v-model="payerId"
            class="input"
            :aria-invalid="!!errors.payer_id"
          >
            <option v-for="person in people" :key="person.id" :value="person.id">
              {{ person.display_name }}{{ person.id === user?.id ? '（我）' : '' }}
            </option>
            <option
              v-if="transaction && !memberIds.has(transaction.payer.id)"
              :value="transaction.payer.id"
            >
              {{ transaction.payer.display_name }}（已離開）
            </option>
          </select>
          <p v-if="errors.payer_id" class="field-error">{{ errors.payer_id }}</p>
        </div>

        <SplitEditor
          v-if="people.length > 1 || (transaction && transaction.shares.length > 1)"
          v-model="draft"
          :people="people"
          :amount="cents"
          :show-errors="tried"
        />
        <p v-if="errors.split" class="field-error">{{ errors.split }}</p>
      </fieldset>
    </form>

    <template #footer>
      <button
        v-if="editing && !locked"
        type="button"
        class="btn"
        :class="confirmingDelete ? 'bg-red-600 text-white hover:bg-red-500' : 'text-red-600 hover:bg-red-50'"
        :disabled="saving"
        @click="remove"
      >
        <AppIcon name="trash" :size="16" />
        {{ confirmingDelete ? '確定刪除？' : '刪除' }}
      </button>
      <div class="ml-auto flex gap-2">
        <button type="button" class="btn-secondary" @click="emit('close')">{{ locked ? '關閉' : '取消' }}</button>
        <button v-if="!locked" type="submit" :form="formId" class="btn-primary" :disabled="saving">
          {{ saving ? '儲存中…' : '儲存' }}
        </button>
      </div>
    </template>
  </AppModal>
</template>
