<script setup lang="ts">
const month = defineModel<string>({ required: true })
const isCurrent = computed(() => month.value === currentMonth())
</script>

<template>
  <div class="inline-flex items-center gap-1 rounded-lg bg-white p-1 ring-1 ring-slate-200">
    <button
      type="button"
      class="btn-icon"
      aria-label="上個月"
      @click="month = shiftMonth(month, -1)"
    >
      <AppIcon name="chevron-left" :size="18" />
    </button>
    <span class="min-w-28 text-center text-sm font-semibold tabular-nums text-slate-800">
      {{ monthLabel(month) }}
    </span>
    <button
      type="button"
      class="btn-icon"
      aria-label="下個月"
      @click="month = shiftMonth(month, 1)"
    >
      <AppIcon name="chevron-right" :size="18" />
    </button>
    <button
      v-if="!isCurrent"
      type="button"
      class="ml-1 rounded-md px-2 py-1 text-xs font-medium text-blue-700 hover:bg-blue-50"
      @click="month = currentMonth()"
    >
      本月
    </button>
  </div>
</template>
