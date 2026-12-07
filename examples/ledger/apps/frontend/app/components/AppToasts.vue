<script setup lang="ts">
const { toasts, dismiss } = useToast()
</script>

<template>
  <div
    class="pointer-events-none fixed inset-x-0 bottom-4 z-50 flex flex-col items-center gap-2 px-4 sm:items-end sm:pr-6"
    aria-live="polite"
  >
    <TransitionGroup
      enter-active-class="transition duration-200 ease-out"
      enter-from-class="translate-y-2 opacity-0"
      leave-active-class="transition duration-150 ease-in"
      leave-to-class="opacity-0"
    >
      <div
        v-for="toast in toasts"
        :key="toast.id"
        role="status"
        class="pointer-events-auto flex w-full max-w-sm items-start gap-2.5 rounded-xl bg-slate-900 px-4 py-3 text-sm text-white shadow-lg"
      >
        <span
          class="mt-0.5 grid size-5 place-items-center rounded-full"
          :class="toast.kind === 'success' ? 'bg-emerald-500' : 'bg-red-500'"
        >
          <AppIcon :name="toast.kind === 'success' ? 'check' : 'x'" :size="14" />
        </span>
        <p class="flex-1 leading-relaxed">{{ toast.message }}</p>
        <button
          type="button"
          class="-mr-1 rounded p-0.5 text-slate-400 hover:text-white"
          aria-label="關閉通知"
          @click="dismiss(toast.id)"
        >
          <AppIcon name="x" :size="16" />
        </button>
      </div>
    </TransitionGroup>
  </div>
</template>
