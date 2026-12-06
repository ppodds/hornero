<script setup lang="ts">
/**
 * The app around every page but the login ones: the group switcher and the pages of the current
 * group in a sidebar on large screens (a top bar below that), and who is logged in.
 */
const route = useRoute()
const groupId = useGroupId()
const { user, logout } = useAuth()
const { data: groups } = useGroups()

interface Link {
  to: string
  label: string
  icon: string
  exact?: boolean
}

const links = computed<Link[]>(() => {
  const id = groupId.value
  if (id == null) return [{ to: '/', label: '我的群組', icon: 'grid', exact: true }]
  const base = `/groups/${id}`
  return [
    { to: base, label: '總覽', icon: 'home', exact: true },
    { to: `${base}/transactions`, label: '收支紀錄', icon: 'list' },
    { to: `${base}/settle`, label: '結算', icon: 'settle' },
    { to: `${base}/members`, label: '成員', icon: 'users' },
    { to: `${base}/categories`, label: '分類', icon: 'tag' },
  ]
})
const isActive = (link: Link) =>
  link.exact ? route.path === link.to : route.path.startsWith(link.to)

/** Switching groups stays on the same page: from one group's settlement to another's. */
function switchGroup(event: Event) {
  const value = (event.target as HTMLSelectElement).value
  if (value === '') return navigateTo('/')
  const page = groupId.value == null ? '' : route.path.replace(/^\/groups\/\d+/, '')
  return navigateTo(`/groups/${value}${page}`)
}

async function signOut() {
  await logout().catch(() => {})
  await navigateTo('/login')
}
</script>

<template>
  <div class="min-h-dvh lg:flex">
    <aside
      class="sticky top-0 z-30 border-b border-slate-200 bg-white/90 backdrop-blur lg:fixed lg:inset-y-0 lg:w-60 lg:border-r lg:border-b-0 lg:bg-white"
    >
      <div class="flex h-full flex-col">
        <div class="flex items-center justify-between gap-2 px-5 pt-4 pb-2 lg:pt-6 lg:pb-4">
          <NuxtLink to="/" class="flex items-center gap-2.5">
            <span class="grid size-8 place-items-center rounded-lg bg-slate-900 text-sm font-bold text-white">帳</span>
            <span class="text-base font-semibold tracking-tight text-ink">記帳本</span>
          </NuxtLink>
          <button type="button" class="btn-ghost lg:hidden" aria-label="登出" @click="signOut">
            <AppIcon name="logout" :size="18" />
          </button>
        </div>

        <div class="px-4 pb-2 lg:pb-4">
          <label for="group-switcher" class="sr-only">目前的群組</label>
          <select
            id="group-switcher"
            class="input font-medium"
            :value="groupId ?? ''"
            @change="switchGroup"
          >
            <option value="">所有群組</option>
            <option v-for="group in groups" :key="group.id" :value="group.id">
              {{ group.name }}
            </option>
          </select>
        </div>

        <nav aria-label="主要導覽" class="overflow-x-auto px-3 pb-2 lg:flex-1 lg:pb-0">
          <ul class="flex gap-1 lg:flex-col">
            <li v-for="link in links" :key="link.to">
              <NuxtLink
                :to="link.to"
                class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium whitespace-nowrap transition"
                :class="
                  isActive(link)
                    ? 'bg-slate-900 text-white'
                    : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                "
                :aria-current="isActive(link) ? 'page' : undefined"
              >
                <AppIcon :name="link.icon" :size="18" />
                {{ link.label }}
              </NuxtLink>
            </li>
            <li v-if="groupId != null" class="lg:hidden">
              <NuxtLink
                to="/"
                class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium whitespace-nowrap text-slate-600 hover:bg-slate-100"
              >
                <AppIcon name="grid" :size="18" />
                所有群組
              </NuxtLink>
            </li>
          </ul>
        </nav>

        <div class="hidden border-t border-slate-100 p-3 lg:block">
          <div v-if="user" class="flex items-center gap-2.5 px-3 py-2">
            <UserAvatar :user="user" />
            <div class="min-w-0 flex-1">
              <p class="truncate text-sm font-medium text-ink">{{ user.display_name }}</p>
              <p class="truncate text-xs text-ink-muted">@{{ user.username }}</p>
            </div>
            <button type="button" class="btn-icon" aria-label="登出" title="登出" @click="signOut">
              <AppIcon name="logout" :size="18" />
            </button>
          </div>
          <a
            href="/api/docs/"
            target="_blank"
            rel="noopener"
            class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm text-slate-600 transition hover:bg-slate-100 hover:text-slate-900"
          >
            <AppIcon name="code" :size="18" />
            API 文件（Swagger）
            <AppIcon name="external" :size="14" class="ml-auto text-slate-400" />
          </a>
        </div>
      </div>
    </aside>

    <main class="min-w-0 flex-1 lg:pl-60">
      <div class="mx-auto max-w-6xl px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
        <slot />
      </div>
    </main>
  </div>
</template>
