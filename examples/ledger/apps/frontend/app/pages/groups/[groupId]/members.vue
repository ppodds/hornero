<script setup lang="ts">
import { ApiError, asApiError } from '~/composables/useApi'
import type { CreatedInvite, Invite, Member } from '~/composables/useApi'

/**
 * Who is in the group, and how others join: an invite link any member can make and share. The
 * owner may also remove members, rename the group and delete it; nobody leaves, or is removed,
 * while they still owe or are owed money.
 */
const api = useApi()
const toast = useToast()
const groupId = useGroupId() as ComputedRef<number>
const { group, members, isOwner, me, refresh } = useGroup(groupId)
const { refresh: refreshGroups } = useGroups()

const invites = useAsyncData(() => `invites-${groupId.value}`, () => api.invites.list(groupId.value), {
  default: (): Invite[] => [],
})

const dateOf = (iso: string) => new Date(iso).toLocaleDateString('zh-TW')

// Inviting.
const expiresIn = ref(7)
const created = ref<CreatedInvite | null>(null)
const inviting = ref(false)
const link = computed(() => (created.value ? `${window.location.origin}/invite/${created.value.code}` : ''))

async function createInvite() {
  inviting.value = true
  try {
    created.value = await api.invites.create(groupId.value, expiresIn.value)
    await invites.refresh()
  } catch (err) {
    toast.error(errorMessage(err, '產生邀請連結失敗，請稍後再試'))
  } finally {
    inviting.value = false
  }
}

async function copyLink() {
  try {
    await navigator.clipboard.writeText(link.value)
    toast.success('已複製邀請連結')
  } catch {
    toast.error('無法複製，請手動選取連結')
  }
}

const canRevoke = (invite: Invite) => isOwner.value || invite.created_by.id === me.value

async function revoke(invite: Invite) {
  try {
    await api.invites.revoke(groupId.value, invite.id)
    if (created.value?.id === invite.id) created.value = null
    toast.success('已撤銷邀請')
  } catch (err) {
    toast.error(errorMessage(err, '撤銷失敗，請稍後再試'))
  } finally {
    await invites.refresh()
  }
}

// Removing a member, or leaving.
const removing = ref<Member | null>(null)
const removingBusy = ref(false)
const leaving = computed(() => removing.value?.user.id === me.value)

async function confirmRemove() {
  const target = removing.value
  if (!target) return
  const self = target.user.id === me.value
  removingBusy.value = true
  try {
    await api.members.remove(groupId.value, target.user.id)
    removing.value = null
    if (self) {
      await refreshGroups()
      toast.success(`已退出「${group.value?.name ?? ''}」`)
      await navigateTo('/')
    } else {
      toast.success(`已將 ${target.user.display_name} 移出群組`)
      await refresh()
    }
  } catch (err) {
    toast.error(
      asApiError(err)?.status === 409
        ? `${self ? '你' : target.user.display_name}還有未結清的款項，請先到「結算」結清`
        : errorMessage(err, '操作失敗，請稍後再試'),
    )
    removing.value = null
  } finally {
    removingBusy.value = false
  }
}

// The owner's settings.
const name = ref('')
const nameError = ref('')
const renaming = ref(false)
watch(group, (value) => (name.value = value?.name ?? ''), { immediate: true })

async function rename() {
  const trimmed = name.value.trim()
  if (!trimmed || [...trimmed].length > 50) {
    nameError.value = '群組名稱需為 1 到 50 個字'
    return
  }
  nameError.value = ''
  renaming.value = true
  try {
    await api.groups.rename(groupId.value, trimmed)
    await Promise.all([refresh(), refreshGroups()])
    toast.success('已更新群組名稱')
  } catch (err) {
    if (err instanceof ApiError && err.status === 422) nameError.value = '群組名稱需為 1 到 50 個字'
    else toast.error(errorMessage(err, '更新失敗，請稍後再試'))
  } finally {
    renaming.value = false
  }
}

const deleting = ref(false)
const deletingBusy = ref(false)

async function confirmDelete() {
  deletingBusy.value = true
  try {
    await api.groups.remove(groupId.value)
    deleting.value = false
    await refreshGroups()
    toast.success(`已刪除「${group.value?.name ?? ''}」`)
    await navigateTo('/')
  } catch (err) {
    deleting.value = false
    toast.error(
      asApiError(err)?.status === 409
        ? '群組裡還有未結清的款項，請先到「結算」結清再刪除'
        : errorMessage(err, '刪除失敗，請稍後再試'),
    )
  } finally {
    deletingBusy.value = false
  }
}
</script>

<template>
  <div>
    <header class="mb-6">
      <h1 class="text-2xl font-semibold tracking-tight text-ink">成員</h1>
      <p class="mt-1 text-sm text-ink-muted">{{ group?.name }}，共 {{ members.length }} 位成員</p>
    </header>

    <div class="grid gap-4 lg:grid-cols-5">
      <section class="card overflow-hidden lg:col-span-3" aria-labelledby="members-title">
        <h2 id="members-title" class="px-5 pt-5 pb-3 text-base font-semibold text-ink">成員列表</h2>
        <ul class="divide-y divide-slate-100 border-t border-slate-100">
          <li v-for="member in members" :key="member.user.id" class="flex items-center gap-3 px-5 py-3">
            <UserAvatar :user="member.user" />
            <div class="min-w-0 flex-1">
              <p class="truncate text-sm font-medium text-ink">
                {{ member.user.display_name }}
                <span v-if="member.user.id === me" class="font-normal text-ink-muted">（我）</span>
              </p>
              <p class="truncate text-xs text-ink-muted">@{{ member.user.username }} · {{ dateOf(member.joined_at) }} 加入</p>
            </div>
            <span
              v-if="member.role === 'owner'"
              class="rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-600"
            >
              擁有者
            </span>
            <button
              v-else-if="member.user.id === me"
              type="button"
              class="btn-ghost text-red-600! hover:bg-red-50!"
              @click="removing = member"
            >
              退出群組
            </button>
            <button
              v-else-if="isOwner"
              type="button"
              class="btn-icon-danger"
              :aria-label="`移除 ${member.user.display_name}`"
              @click="removing = member"
            >
              <AppIcon name="trash" :size="18" />
            </button>
          </li>
        </ul>
      </section>

      <section class="card p-5 lg:col-span-2" aria-labelledby="invite-title">
        <h2 id="invite-title" class="text-base font-semibold text-ink">邀請成員</h2>
        <p class="mt-1 text-sm text-ink-muted">產生一個邀請連結，分享給要加入的人。登入後打開連結就能加入。</p>
        <div class="mt-4 flex flex-wrap items-end gap-2">
          <div>
            <label for="invite-days" class="field-label">有效期限</label>
            <select id="invite-days" v-model.number="expiresIn" class="input h-9 w-28">
              <option :value="1">1 天</option>
              <option :value="7">7 天</option>
              <option :value="30">30 天</option>
            </select>
          </div>
          <button type="button" class="btn-primary h-9" :disabled="inviting" @click="createInvite">
            <AppIcon name="link" :size="16" />
            產生邀請連結
          </button>
        </div>

        <div v-if="created" class="mt-4 rounded-xl bg-slate-50 p-3 ring-1 ring-slate-200">
          <label for="invite-link" class="field-label">邀請連結</label>
          <div class="flex gap-2">
            <input id="invite-link" :value="link" readonly class="input font-mono text-xs!" @focus="($event.target as HTMLInputElement).select()">
            <button type="button" class="btn-secondary shrink-0" @click="copyLink">
              <AppIcon name="copy" :size="16" />
              複製
            </button>
          </div>
          <p class="mt-2 text-xs text-ink-muted">
            連結只會顯示這一次，{{ dateOf(created.expires_at) }} 前有效。也可以只分享邀請碼
            <code class="rounded bg-white px-1 font-mono">{{ created.code }}</code>。
          </p>
        </div>

        <template v-if="invites.data.value.length">
          <h3 class="mt-5 text-sm font-medium text-slate-700">有效的邀請</h3>
          <ul class="mt-2 divide-y divide-slate-100 text-sm">
            <li v-for="invite in invites.data.value" :key="invite.id" class="flex items-center gap-2 py-2">
              <span class="min-w-0 flex-1 truncate text-ink-muted">
                {{ invite.created_by.display_name }} 建立 · {{ dateOf(invite.expires_at) }} 到期
              </span>
              <button
                v-if="canRevoke(invite)"
                type="button"
                class="btn-ghost text-xs! text-red-600!"
                @click="revoke(invite)"
              >
                撤銷
              </button>
            </li>
          </ul>
        </template>
      </section>
    </div>

    <section v-if="isOwner" class="card mt-4 p-5" aria-labelledby="settings-title">
      <h2 id="settings-title" class="text-base font-semibold text-ink">群組設定</h2>
      <form class="mt-3 flex flex-wrap items-start gap-2" novalidate @submit.prevent="rename">
        <div class="min-w-60 flex-1">
          <label for="group-name" class="sr-only">群組名稱</label>
          <input
            id="group-name"
            v-model="name"
            type="text"
            maxlength="50"
            class="input"
            :aria-invalid="!!nameError"
          >
          <p v-if="nameError" class="field-error">{{ nameError }}</p>
        </div>
        <button type="submit" class="btn-secondary" :disabled="renaming || name.trim() === group?.name">
          更新名稱
        </button>
      </form>
      <div class="mt-5 flex flex-wrap items-center justify-between gap-3 border-t border-slate-100 pt-4">
        <p class="text-sm text-ink-muted">刪除群組會一併刪除所有紀錄與結算，必須先結清所有款項。</p>
        <button type="button" class="btn text-red-600 ring-1 ring-red-200 hover:bg-red-50" @click="deleting = true">
          <AppIcon name="trash" :size="16" />
          刪除群組
        </button>
      </div>
    </section>

    <ConfirmDialog
      :open="!!removing"
      :title="leaving ? '退出群組' : '移除成員'"
      :message="
        leaving
          ? `要退出「${group?.name ?? ''}」嗎？退出後需要新的邀請才能再加入。`
          : `要將 ${removing?.user.display_name ?? ''} 移出群組嗎？${removing?.user.display_name ?? ''} 記過的紀錄會保留。`
      "
      :confirm-label="leaving ? '退出' : '移除'"
      :busy="removingBusy"
      @close="removing = null"
      @confirm="confirmRemove"
    />
    <ConfirmDialog
      :open="deleting"
      title="刪除群組"
      :message="`要刪除「${group?.name ?? ''}」嗎？所有紀錄、分類與結算都會一起刪除，這個動作無法復原。`"
      confirm-label="刪除群組"
      :busy="deletingBusy"
      @close="deleting = false"
      @confirm="confirmDelete"
    />
  </div>
</template>
