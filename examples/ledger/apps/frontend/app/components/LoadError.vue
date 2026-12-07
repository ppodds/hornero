<script setup lang="ts">
/** A banner for a page whose data failed to load, with a retry. */
const props = defineProps<{ error: unknown }>()
const emit = defineEmits<{ retry: [] }>()
const message = computed(() => errorMessage(props.error, '資料載入失敗'))
</script>

<template>
  <div
    v-if="error"
    role="alert"
    class="mb-4 flex items-center gap-3 rounded-xl bg-red-50 px-4 py-3 text-sm text-red-800 ring-1 ring-red-200"
  >
    <AppIcon name="warning" :size="18" class="text-red-600" />
    <span class="flex-1">{{ message }}</span>
    <button type="button" class="font-medium underline-offset-2 hover:underline" @click="emit('retry')">
      重試
    </button>
  </div>
</template>
