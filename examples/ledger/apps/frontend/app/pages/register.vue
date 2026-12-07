<script setup lang="ts">
import { ApiError } from '~/composables/useApi'

definePageMeta({ layout: 'auth' })

const route = useRoute()
const { register } = useAuth()
const username = ref('')
const displayName = ref('')
const password = ref('')
const errors = ref<Record<string, string>>({})
const busy = ref(false)

/** Usernames are stored in lowercase, so `Alice` and `alice` are the same person. */
const normalized = computed(() => username.value.trim().toLowerCase())

function validate(): boolean {
  const found: Record<string, string> = {}
  if (!/^[a-z0-9_]{3,32}$/.test(normalized.value)) {
    found.username = '3 到 32 個字元，只能用英文字母、數字與底線'
  }
  const name = displayName.value.trim()
  if (!name) found.display_name = '請輸入顯示名稱'
  else if ([...name].length > 50) found.display_name = '顯示名稱最多 50 個字'
  if ([...password.value].length < 8) found.password = '密碼至少 8 個字元'
  else if ([...password.value].length > 128) found.password = '密碼最多 128 個字元'
  errors.value = found
  return Object.keys(found).length === 0
}

const fieldMessages: Record<string, string> = {
  username: '3 到 32 個字元，只能用英文字母、數字與底線',
  display_name: '顯示名稱需為 1 到 50 個字',
  password: '密碼需為 8 到 128 個字元',
}

async function submit() {
  if (!validate()) return
  busy.value = true
  try {
    await register({
      username: normalized.value,
      display_name: displayName.value.trim(),
      password: password.value,
    })
    await navigateTo(safeRedirect(route.query.redirect))
  } catch (err) {
    if (err instanceof ApiError && err.status === 409) {
      errors.value = { username: `「${normalized.value}」已經有人使用` }
    } else if (err instanceof ApiError && err.status === 422) {
      errors.value = Object.fromEntries(
        Object.keys(err.fieldErrors).map((path) => [path, fieldMessages[path] ?? '格式不正確']),
      )
    } else {
      errors.value = { form: errorMessage(err, '註冊失敗，請稍後再試') }
    }
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div>
    <h1 class="text-xl font-semibold text-ink">建立帳號</h1>
    <p class="mt-1 text-sm text-ink-muted">註冊後會自動建立你的個人帳本</p>
    <form class="mt-6 space-y-4" novalidate @submit.prevent="submit">
      <div>
        <label for="register-username" class="field-label">使用者名稱</label>
        <input
          id="register-username"
          v-model="username"
          type="text"
          autocomplete="username"
          autocapitalize="none"
          autofocus
          class="input"
          :aria-invalid="!!errors.username"
        >
        <p v-if="errors.username" class="field-error">{{ errors.username }}</p>
        <p v-else class="mt-1 text-xs text-ink-muted">登入用，之後不能更改</p>
      </div>
      <div>
        <label for="register-display-name" class="field-label">顯示名稱</label>
        <input
          id="register-display-name"
          v-model="displayName"
          type="text"
          autocomplete="nickname"
          maxlength="50"
          class="input"
          :aria-invalid="!!errors.display_name"
        >
        <p v-if="errors.display_name" class="field-error">{{ errors.display_name }}</p>
        <p v-else class="mt-1 text-xs text-ink-muted">群組成員看到的名字</p>
      </div>
      <div>
        <label for="register-password" class="field-label">密碼</label>
        <input
          id="register-password"
          v-model="password"
          type="password"
          autocomplete="new-password"
          class="input"
          :aria-invalid="!!errors.password"
        >
        <p v-if="errors.password" class="field-error">{{ errors.password }}</p>
      </div>
      <p v-if="errors.form" role="alert" class="text-sm text-bad-ink">{{ errors.form }}</p>
      <button type="submit" class="btn-primary w-full" :disabled="busy">
        {{ busy ? '建立中…' : '註冊' }}
      </button>
    </form>
    <p class="mt-6 text-center text-sm text-ink-muted">
      已經有帳號？
      <NuxtLink :to="{ path: '/login', query: route.query }" class="font-medium text-blue-700 hover:underline">
        登入
      </NuxtLink>
    </p>
  </div>
</template>
