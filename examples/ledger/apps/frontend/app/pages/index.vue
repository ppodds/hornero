<script setup lang="ts">
import { ApiError } from '~/composables/useApi'

/** Every group the user is in, with where they stand in each; and the way into new ones. */
const api = useApi()
const toast = useToast()
const { data: groups, status, error, refresh } = useGroups()

// A new group.
const creating = ref(false)
const name = ref('')
const nameError = ref('')
const saving = ref(false)

function openNew() {
  name.value = ''
  nameError.value = ''
  creating.value = true
}

async function create() {
  const trimmed = name.value.trim()
  if (!trimmed || [...trimmed].length > 50) {
    nameError.value = '群組名稱需為 1 到 50 個字'
    return
  }
  saving.value = true
  try {
    const group = await api.groups.create(trimmed)
    await refresh()
    toast.success(`已建立「${group.name}」`)
    creating.value = false
    await navigateTo(`/groups/${group.id}/members`)
  } catch (err) {
    if (err instanceof ApiError && err.status === 422) nameError.value = '群組名稱需為 1 到 50 個字'
    else toast.error(errorMessage(err, '建立失敗，請稍後再試'))
  } finally {
    saving.value = false
  }
}

// Joining with a link or a code someone shared.
const invite = ref('')
const inviteError = ref('')

/** The code of an invite link (`…/invite/<code>`), or the code itself. */
function inviteCode(text: string): string | null {
  const trimmed = text.trim()
  const match = /\/invite\/([A-Za-z0-9_-]+)\/?$/.exec(trimmed) ?? /^([A-Za-z0-9_-]{10,})$/.exec(trimmed)
  return match?.[1] ?? null
}

function join() {
  const code = inviteCode(invite.value)
  if (!code) {
    inviteError.value = '請貼上邀請連結或邀請碼'
    return
  }
  return navigateTo(`/invite/${code}`)
}
</script>

<template>
  <div>
    <header class="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div>
        <h1 class="text-2xl font-semibold tracking-tight text-ink">我的群組</h1>
        <p class="mt-1 text-sm text-ink-muted">每個群組有自己的紀錄、分類與結算</p>
      </div>
      <button type="button" class="btn-primary" @click="openNew">
        <AppIcon name="plus" :size="18" />
        建立群組
      </button>
    </header>

    <LoadError :error="error" @retry="refresh()" />

    <ul v-if="groups.length" class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3" aria-label="群組">
      <li v-for="group in groups" :key="group.id">
        <NuxtLink
          :to="`/groups/${group.id}`"
          class="card flex h-full flex-col gap-3 p-5 transition hover:ring-slate-300 focus-visible:outline-2 focus-visible:outline-blue-600"
        >
          <div class="flex items-start justify-between gap-2">
            <h2 class="text-base font-semibold text-ink">{{ group.name }}</h2>
            <span
              v-if="group.my_role === 'owner'"
              class="shrink-0 rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-600"
            >
              擁有者
            </span>
          </div>
          <p class="text-sm text-ink-muted">{{ group.member_count }} 位成員</p>
          <p class="mt-auto text-sm font-medium tabular-nums">
            <BalanceText :cents="group.my_balance" />
          </p>
        </NuxtLink>
      </li>
    </ul>
    <p v-else-if="status !== 'pending' && !error" class="card px-5 py-14 text-center text-sm text-ink-muted">
      你還沒有任何群組
    </p>

    <section class="card mt-6 p-5" aria-labelledby="join-title">
      <h2 id="join-title" class="text-base font-semibold text-ink">加入群組</h2>
      <p class="mt-1 text-sm text-ink-muted">貼上別人分享給你的邀請連結或邀請碼</p>
      <form class="mt-3 flex flex-wrap gap-2" novalidate @submit.prevent="join">
        <label for="join-invite" class="sr-only">邀請連結或邀請碼</label>
        <input
          id="join-invite"
          v-model="invite"
          type="text"
          autocomplete="off"
          placeholder="https://…/invite/… 或邀請碼"
          class="input min-w-60 flex-1"
          :aria-invalid="!!inviteError"
          @input="inviteError = ''"
        >
        <button type="submit" class="btn-secondary">
          <AppIcon name="link" :size="16" />
          前往
        </button>
      </form>
      <p v-if="inviteError" class="field-error">{{ inviteError }}</p>
    </section>

    <AppModal :open="creating" title="建立群組" @close="creating = false">
      <form id="new-group" novalidate @submit.prevent="create">
        <label for="new-group-name" class="field-label">群組名稱</label>
        <input
          id="new-group-name"
          v-model="name"
          type="text"
          maxlength="50"
          placeholder="例如：東京五日遊、室友"
          autofocus
          class="input"
          :aria-invalid="!!nameError"
        >
        <p v-if="nameError" class="field-error">{{ nameError }}</p>
        <p v-else class="mt-1 text-xs text-ink-muted">建立後你是擁有者，可以邀請其他人加入</p>
      </form>
      <template #footer>
        <div class="ml-auto flex gap-2">
          <button type="button" class="btn-secondary" @click="creating = false">取消</button>
          <button type="submit" form="new-group" class="btn-primary" :disabled="saving">
            {{ saving ? '建立中…' : '建立' }}
          </button>
        </div>
      </template>
    </AppModal>
  </div>
</template>
