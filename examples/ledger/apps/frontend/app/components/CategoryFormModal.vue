<script setup lang="ts">
import { ApiError } from '~/composables/useApi'
import type { Category, Kind } from '~/composables/useApi'

/** Creates a category, or renames and restyles one. The kind is fixed once created. */
const props = defineProps<{
  open: boolean
  groupId: number
  category?: Category | null
  defaultKind?: Kind
}>()
const emit = defineEmits<{ close: []; saved: [] }>()

const api = useApi()
const toast = useToast()

const COLORS = [
  '#ef4444', '#f97316', '#f59e0b', '#eab308', '#84cc16', '#22c55e', '#10b981', '#14b8a6',
  '#06b6d4', '#0ea5e9', '#3b82f6', '#6366f1', '#8b5cf6', '#a855f7', '#ec4899', '#64748b',
]
const ICONS = [
  '🍜', '🍱', '☕', '🧋', '🛒', '🛍️', '👕', '🚌', '🚗', '⛽', '🏠', '💡',
  '📱', '🎮', '🎬', '✈️', '💊', '📚', '🎁', '🐶', '💼', '💰', '📈', '🧾',
]

const name = ref('')
const kind = ref<Kind>('expense')
const color = ref(COLORS[1]!)
const icon = ref(ICONS[0]!)
const errors = ref<Record<string, string>>({})
const saving = ref(false)
const formId = useId()
const editing = computed(() => !!props.category)

watch(
  () => props.open,
  (open) => {
    if (!open) return
    errors.value = {}
    name.value = props.category?.name ?? ''
    kind.value = props.category?.kind ?? props.defaultKind ?? 'expense'
    color.value = props.category?.color ?? COLORS[1]!
    icon.value = props.category?.icon ?? ICONS[0]!
  },
  { immediate: true },
)

function validate(): boolean {
  const found: Record<string, string> = {}
  const trimmed = name.value.trim()
  if (!trimmed) found.name = '請輸入名稱'
  else if ([...trimmed].length > 30) found.name = '名稱最多 30 個字'
  if (!/^#[0-9a-fA-F]{6}$/.test(color.value)) found.color = '請選擇顏色'
  const iconLength = [...icon.value.trim()].length
  if (iconLength === 0) found.icon = '請選擇或輸入圖示'
  else if (iconLength > 8) found.icon = '圖示最多 8 個字元'
  errors.value = found
  return Object.keys(found).length === 0
}

async function submit() {
  if (!validate()) return
  saving.value = true
  const fields = { name: name.value.trim(), color: color.value, icon: icon.value.trim() }
  try {
    if (props.category) {
      await api.categories.update(props.groupId, props.category.id, fields)
      toast.success('已更新分類')
    } else {
      await api.categories.create(props.groupId, { ...fields, kind: kind.value })
      toast.success('已新增分類')
    }
    emit('saved')
    emit('close')
  } catch (err) {
    if (err instanceof ApiError && err.status === 409) {
      errors.value = { name: `${kind.value === 'income' ? '收入' : '支出'}分類中已經有「${fields.name}」` }
    } else if (err instanceof ApiError && err.status === 422) {
      errors.value = Object.fromEntries(
        Object.keys(err.fieldErrors).map((path) => [path, '格式不正確']),
      )
    } else {
      toast.error(errorMessage(err, '儲存失敗，請稍後再試'))
    }
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <AppModal :open="open" :title="editing ? '編輯分類' : '新增分類'" @close="emit('close')">
    <form :id="formId" class="space-y-5" novalidate @submit.prevent="submit">
      <div class="flex items-center gap-4 rounded-xl bg-slate-50 p-3">
        <CategoryIcon :icon="icon || '?'" :color="color" size="lg" />
        <div class="min-w-0">
          <div class="truncate font-medium text-ink">{{ name.trim() || '分類名稱' }}</div>
          <div class="text-xs text-ink-muted">{{ kind === 'income' ? '收入' : '支出' }}分類</div>
        </div>
      </div>

      <div v-if="!editing">
        <span class="field-label">類型</span>
        <SegmentedControl
          v-model="kind"
          label="類型"
          :options="[
            { value: 'expense', label: '支出' },
            { value: 'income', label: '收入' },
          ]"
        />
      </div>
      <p v-else class="text-xs text-ink-muted">
        分類建立後不能更改類型，否則其下的紀錄會改變收支方向。
      </p>

      <div>
        <label :for="`${formId}-name`" class="field-label">名稱</label>
        <input
          :id="`${formId}-name`"
          v-model="name"
          type="text"
          maxlength="30"
          placeholder="例如：餐飲"
          autofocus
          class="input"
          :aria-invalid="!!errors.name"
        >
        <p v-if="errors.name" class="field-error">{{ errors.name }}</p>
      </div>

      <fieldset>
        <legend class="field-label">圖示</legend>
        <div class="grid grid-cols-8 gap-1.5">
          <button
            v-for="choice in ICONS"
            :key="choice"
            type="button"
            class="grid aspect-square place-items-center rounded-lg text-xl transition outline-none focus-visible:ring-2 focus-visible:ring-blue-600"
            :class="icon === choice ? 'bg-slate-900' : 'bg-slate-50 hover:bg-slate-100'"
            :aria-pressed="icon === choice"
            :aria-label="choice"
            @click="icon = choice"
          >
            {{ choice }}
          </button>
        </div>
        <input
          v-model="icon"
          type="text"
          maxlength="8"
          aria-label="自訂圖示"
          placeholder="或輸入任何 emoji"
          class="input mt-2"
          :aria-invalid="!!errors.icon"
        >
        <p v-if="errors.icon" class="field-error">{{ errors.icon }}</p>
      </fieldset>

      <fieldset>
        <legend class="field-label">顏色</legend>
        <div class="flex flex-wrap items-center gap-2">
          <button
            v-for="choice in COLORS"
            :key="choice"
            type="button"
            class="grid size-7 place-items-center rounded-full ring-offset-2 transition outline-none focus-visible:ring-2 focus-visible:ring-blue-600"
            :class="{ 'ring-2 ring-slate-900': color === choice }"
            :style="{ backgroundColor: choice }"
            :aria-pressed="color === choice"
            :aria-label="`顏色 ${choice}`"
            @click="color = choice"
          >
            <AppIcon v-if="color === choice" name="check" :size="14" class="text-white" />
          </button>
          <label class="relative grid size-7 cursor-pointer place-items-center rounded-full bg-[conic-gradient(red,yellow,lime,aqua,blue,magenta,red)]" title="自訂顏色">
            <span class="sr-only">自訂顏色</span>
            <input v-model="color" type="color" class="absolute inset-0 cursor-pointer opacity-0">
          </label>
        </div>
        <p v-if="errors.color" class="field-error">{{ errors.color }}</p>
      </fieldset>
    </form>

    <template #footer>
      <div class="ml-auto flex gap-2">
        <button type="button" class="btn-secondary" @click="emit('close')">取消</button>
        <button type="submit" :form="formId" class="btn-primary" :disabled="saving">
          {{ saving ? '儲存中…' : '儲存' }}
        </button>
      </div>
    </template>
  </AppModal>
</template>
