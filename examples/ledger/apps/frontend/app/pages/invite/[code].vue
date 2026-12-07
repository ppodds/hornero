<script setup lang="ts">
import { ApiError, asApiError } from '~/composables/useApi'

/** Where an invite link leads: what the group is, and a button to join it. */
const route = useRoute()
const api = useApi()
const toast = useToast()
const code = computed(() => String(route.params.code))
const { refresh: refreshGroups } = useGroups()

const preview = useAsyncData(`invite-${code.value}`, () => api.invites.preview(code.value))
const invalid = computed(() => asApiError(preview.error.value)?.status === 404)
const joining = ref(false)

async function accept() {
  const group = preview.data.value?.group
  if (!group) return
  joining.value = true
  try {
    await api.invites.accept(code.value)
    await refreshGroups()
    toast.success(`已加入「${group.name}」`)
    await navigateTo(`/groups/${group.id}`)
  } catch (err) {
    if (err instanceof ApiError && err.status === 409 && preview.data.value) {
      toast.error(
        err.problem.detail?.includes('full')
          ? '這個群組已經滿了（最多 50 人）'
          : '你已經是這個群組的成員',
      )
      await preview.refresh()
    } else if (err instanceof ApiError && err.status === 404) {
      await preview.refresh()
    } else {
      toast.error(errorMessage(err, '加入失敗，請稍後再試'))
    }
  } finally {
    joining.value = false
  }
}
</script>

<template>
  <div class="mx-auto max-w-md pt-6">
    <div v-if="invalid" class="card p-6 text-center">
      <h1 class="text-lg font-semibold text-ink">邀請連結無效</h1>
      <p class="mt-2 text-sm text-ink-muted">這個邀請可能已經過期或被撤銷，請向群組成員要一個新的連結。</p>
      <NuxtLink to="/" class="btn-secondary mt-5">回到我的群組</NuxtLink>
    </div>
    <LoadError v-else-if="preview.error.value" :error="preview.error.value" @retry="preview.refresh()" />
    <div v-else-if="preview.data.value" class="card p-6 text-center">
      <p class="text-sm text-ink-muted">
        {{ preview.data.value.invited_by.display_name }} 邀請你加入
      </p>
      <h1 class="mt-2 text-2xl font-semibold tracking-tight text-ink">{{ preview.data.value.group.name }}</h1>
      <p class="mt-1 text-sm text-ink-muted">目前 {{ preview.data.value.group.member_count }} 位成員</p>
      <template v-if="preview.data.value.already_member">
        <p class="mt-5 text-sm text-ink">你已經是這個群組的成員。</p>
        <NuxtLink :to="`/groups/${preview.data.value.group.id}`" class="btn-primary mt-4">前往群組</NuxtLink>
      </template>
      <template v-else>
        <button type="button" class="btn-primary mt-6 w-full" :disabled="joining" @click="accept">
          {{ joining ? '加入中…' : '加入群組' }}
        </button>
        <p class="mt-3 text-xs text-ink-muted">
          邀請在 {{ new Date(preview.data.value.expires_at).toLocaleDateString('zh-TW') }} 前有效
        </p>
      </template>
    </div>
  </div>
</template>
