<template>
  <div class="grid min-h-dvh place-items-center px-4 py-10">
    <div class="w-full max-w-sm">
      <div class="mb-6 flex items-center justify-center gap-2.5">
        <span class="grid size-9 place-items-center rounded-lg bg-slate-900 text-base font-bold text-white">帳</span>
        <span class="text-lg font-semibold tracking-tight text-ink">記帳本</span>
      </div>
      <div class="card p-6">
        <slot />
      </div>
      <p class="mt-6 text-center text-xs text-ink-muted">hornero + Nuxt 範例應用</p>
    </div>
  </div>
</template>
