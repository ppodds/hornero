<script setup lang="ts">
import { ApiError } from '~/composables/useApi'
import type { Category, Kind } from '~/composables/useApi'

const groupId = useGroupId() as ComputedRef<number>
const api = useApi()
const toast = useToast()
const { ofKind, refresh, error } = useCategories(groupId)

const sections: { kind: Kind; title: string }[] = [
  { kind: 'expense', title: '支出分類' },
  { kind: 'income', title: '收入分類' },
]

const modalOpen = ref(false)
const editing = ref<Category | null>(null)
const newKind = ref<Kind>('expense')

function openNew(kind: Kind) {
  editing.value = null
  newKind.value = kind
  modalOpen.value = true
}

function openEdit(category: Category) {
  editing.value = category
  modalOpen.value = true
}

const deleting = ref<Category | null>(null)
const deletingBusy = ref(false)

async function confirmDelete() {
  const target = deleting.value
  if (!target) return
  deletingBusy.value = true
  try {
    await api.categories.remove(groupId.value, target.id)
    toast.success(`已刪除「${target.name}」`)
    await refresh()
  } catch (err) {
    // The API refuses with 409 while transactions are filed under the category.
    toast.error(
      err instanceof ApiError && err.status === 409
        ? `「${target.name}」底下還有紀錄，請先把它們移到其他分類或刪除後再試`
        : errorMessage(err, '刪除失敗，請稍後再試'),
    )
  } finally {
    deletingBusy.value = false
    deleting.value = null
  }
}
</script>

<template>
  <div>
    <header class="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div>
        <h1 class="text-2xl font-semibold tracking-tight text-ink">分類管理</h1>
        <p class="mt-1 text-sm text-ink-muted">每筆紀錄的收支方向由它的分類決定</p>
      </div>
      <button type="button" class="btn-primary" @click="openNew('expense')">
        <AppIcon name="plus" :size="18" />
        新增分類
      </button>
    </header>

    <LoadError :error="error" @retry="refresh()" />

    <div class="grid gap-4 lg:grid-cols-2">
      <section
        v-for="section in sections"
        :key="section.kind"
        class="card overflow-hidden"
        :aria-labelledby="`section-${section.kind}`"
      >
        <header class="flex items-center justify-between px-5 pt-5 pb-3">
          <h2 :id="`section-${section.kind}`" class="flex items-center gap-2 text-base font-semibold text-ink">
            <span
              class="size-2.5 rounded-sm"
              :class="section.kind === 'income' ? 'bg-income' : 'bg-expense'"
              aria-hidden="true"
            />
            {{ section.title }}
            <span class="text-sm font-normal text-ink-muted">{{ ofKind(section.kind).length }}</span>
          </h2>
          <button type="button" class="btn-ghost text-sm" @click="openNew(section.kind)">
            <AppIcon name="plus" :size="16" />
            新增
          </button>
        </header>

        <ul v-if="ofKind(section.kind).length" class="divide-y divide-slate-100 border-t border-slate-100">
          <li
            v-for="category in ofKind(section.kind)"
            :key="category.id"
            class="group flex items-center gap-3 px-5 py-2.5 hover:bg-slate-50"
          >
            <CategoryIcon :icon="category.icon" :color="category.color" />
            <span class="min-w-0 flex-1 truncate text-sm font-medium text-ink">{{ category.name }}</span>
            <NuxtLink
              :to="{ path: `/groups/${groupId}/transactions`, query: { category_id: category.id, range: 'all' } }"
              class="rounded-md px-2 py-1 text-xs text-blue-700 hover:bg-blue-50"
            >
              查看紀錄
            </NuxtLink>
            <button type="button" class="btn-icon" :aria-label="`編輯 ${category.name}`" @click="openEdit(category)">
              <AppIcon name="pencil" :size="18" />
            </button>
            <button
              type="button"
              class="btn-icon-danger"
              :aria-label="`刪除 ${category.name}`"
              @click="deleting = category"
            >
              <AppIcon name="trash" :size="18" />
            </button>
          </li>
        </ul>
        <p v-else class="border-t border-slate-100 px-5 py-10 text-center text-sm text-ink-muted">
          還沒有{{ section.title }}
        </p>
      </section>
    </div>

    <CategoryFormModal
      :open="modalOpen"
      :group-id="groupId"
      :category="editing"
      :default-kind="newKind"
      @close="modalOpen = false"
      @saved="refresh()"
    />
    <ConfirmDialog
      :open="!!deleting"
      title="刪除分類"
      :message="`要刪除「${deleting?.name ?? ''}」嗎？只有沒有任何紀錄的分類可以刪除。`"
      :busy="deletingBusy"
      @close="deleting = null"
      @confirm="confirmDelete"
    />
  </div>
</template>
