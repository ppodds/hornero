<script setup lang="ts">
import { ApiError } from '~/composables/useApi'

definePageMeta({ layout: 'auth' })

const route = useRoute()
const { login } = useAuth()
const username = ref('')
const password = ref('')
const error = ref('')
const busy = ref(false)

async function submit() {
  if (!username.value.trim() || !password.value) {
    error.value = '請輸入使用者名稱與密碼'
    return
  }
  busy.value = true
  error.value = ''
  try {
    await login({ username: username.value.trim(), password: password.value })
    await navigateTo(safeRedirect(route.query.redirect))
  } catch (err) {
    // The API gives the same answer for an unknown user and a wrong password.
    error.value =
      err instanceof ApiError && err.status === 401
        ? '使用者名稱或密碼錯誤'
        : errorMessage(err, '登入失敗，請稍後再試')
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div>
    <h1 class="text-xl font-semibold text-ink">登入</h1>
    <p class="mt-1 text-sm text-ink-muted">和朋友一起記帳、分帳、結算</p>
    <form class="mt-6 space-y-4" novalidate @submit.prevent="submit">
      <div>
        <label for="login-username" class="field-label">使用者名稱</label>
        <input
          id="login-username"
          v-model="username"
          type="text"
          autocomplete="username"
          autocapitalize="none"
          autofocus
          class="input"
        >
      </div>
      <div>
        <label for="login-password" class="field-label">密碼</label>
        <input
          id="login-password"
          v-model="password"
          type="password"
          autocomplete="current-password"
          class="input"
        >
      </div>
      <p v-if="error" role="alert" class="text-sm text-bad-ink">{{ error }}</p>
      <button type="submit" class="btn-primary w-full" :disabled="busy">
        {{ busy ? '登入中…' : '登入' }}
      </button>
    </form>
    <p class="mt-6 text-center text-sm text-ink-muted">
      還沒有帳號？
      <NuxtLink :to="{ path: '/register', query: route.query }" class="font-medium text-blue-700 hover:underline">
        註冊
      </NuxtLink>
    </p>
  </div>
</template>
