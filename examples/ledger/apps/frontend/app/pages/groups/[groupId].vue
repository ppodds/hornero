<script setup lang="ts">
import { asApiError } from '~/composables/useApi'

/**
 * The parent of every page of a group. A group that does not exist and a group the user is not
 * in look the same (the API answers 404 to both), and get the same page here.
 */
const groupId = useGroupId() as ComputedRef<number>
const { error, refresh } = useGroup(groupId)
const missing = computed(() => asApiError(error.value)?.status === 404)
</script>

<template>
  <div v-if="missing" class="mx-auto max-w-md pt-6">
    <div class="card p-6 text-center">
      <h1 class="text-lg font-semibold text-ink">找不到這個群組</h1>
      <p class="mt-2 text-sm text-ink-muted">群組可能已經刪除，或你已經不是它的成員。</p>
      <NuxtLink to="/" class="btn-secondary mt-5">回到我的群組</NuxtLink>
    </div>
  </div>
  <div v-else>
    <LoadError :error="error" @retry="refresh()" />
    <NuxtPage />
  </div>
</template>
