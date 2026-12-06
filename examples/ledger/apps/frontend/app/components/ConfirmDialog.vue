<script setup lang="ts">
/** Asks before doing something; `primary` for a step forward, red (the default) for a loss. */
defineProps<{
  open: boolean
  title: string
  message: string
  confirmLabel?: string
  busy?: boolean
  primary?: boolean
}>()
const emit = defineEmits<{ close: []; confirm: [] }>()
</script>

<template>
  <AppModal :open="open" :title="title" @close="emit('close')">
    <p class="text-sm leading-relaxed text-slate-600">{{ message }}</p>
    <template #footer>
      <div class="ml-auto flex gap-2">
        <button type="button" class="btn-secondary" @click="emit('close')">取消</button>
        <button
          type="button"
          :class="primary ? 'btn-primary' : 'btn-danger'"
          :disabled="busy"
          autofocus
          @click="emit('confirm')"
        >
          {{ confirmLabel ?? '刪除' }}
        </button>
      </div>
    </template>
  </AppModal>
</template>
