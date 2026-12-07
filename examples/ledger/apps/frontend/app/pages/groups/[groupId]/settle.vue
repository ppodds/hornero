<script setup lang="ts">
import { asApiError } from '~/composables/useApi'
import type { Settlement } from '~/composables/useApi'

/**
 * Settling up. Everyone's balance from what they paid and what they owe; the fewest transfers
 * that bring every balance to zero; and, once those transfers are made (outside the app),
 * confirming them records a settlement that evens the books. Settlements can be undone.
 */
const api = useApi()
const toast = useToast()
const groupId = useGroupId() as ComputedRef<number>
const { isOwner, me } = useGroup(groupId)
const { refresh: refreshGroups } = useGroups()

const balances = useAsyncData(() => `balances-${groupId.value}`, () => api.settlements.balances(groupId.value))
const plan = useAsyncData(() => `plan-${groupId.value}`, () => api.settlements.plan(groupId.value))
const history = useAsyncData(() => `settlements-${groupId.value}`, () => api.settlements.list(groupId.value), {
  default: (): Settlement[] => [],
})
const error = computed(() => balances.error.value ?? plan.error.value ?? history.error.value)
const refreshAll = () => Promise.all([balances.refresh(), plan.refresh(), history.refresh(), refreshGroups()])

const transfers = computed(() => plan.data.value?.transfers ?? [])
const nameOf = (user: { id: number; display_name: string }) => (user.id === me.value ? '我' : user.display_name)
const dateOf = (iso: string) => new Date(iso).toLocaleString('zh-TW', { dateStyle: 'medium', timeStyle: 'short' })

/** Members first, then people who left but still appear in the books. */
const rows = computed(() =>
  [...(balances.data.value?.members ?? [])].sort((a, b) => Number(b.is_member) - Number(a.is_member)),
)

// Confirming the plan.
const confirming = ref(false)
const confirmBusy = ref(false)

async function confirm() {
  const current = plan.data.value
  if (!current) return
  confirmBusy.value = true
  try {
    await api.settlements.confirm(groupId.value, current.revision)
    toast.success(`已記錄結算，共 ${current.transfers.length} 筆轉帳`)
  } catch (err) {
    const detail = asApiError(err)?.problem.detail ?? ''
    toast.error(
      asApiError(err)?.status === 409
        ? detail.startsWith('nothing')
          ? '目前沒有需要結算的款項'
          : '帳目在你檢視之後有變動，已更新結算建議，請再確認一次'
        : errorMessage(err, '結算失敗，請稍後再試'),
    )
  } finally {
    confirming.value = false
    confirmBusy.value = false
    await refreshAll()
  }
}

// Undoing a settlement.
const undoing = ref<Settlement | null>(null)
const undoBusy = ref(false)
const canUndo = (settlement: Settlement) => isOwner.value || settlement.created_by.id === me.value

async function undo() {
  const target = undoing.value
  if (!target) return
  undoBusy.value = true
  try {
    await api.settlements.undo(groupId.value, target.id)
    toast.success('已復原這次結算')
  } catch (err) {
    const status = asApiError(err)?.status
    toast.error(
      status === 409
        ? '這次結算牽涉到已離開群組的成員，無法復原'
        : status === 403
          ? '只有確認結算的人或群組擁有者可以復原'
          : errorMessage(err, '復原失敗，請稍後再試'),
    )
  } finally {
    undoing.value = null
    undoBusy.value = false
    await refreshAll()
  }
}
</script>

<template>
  <div>
    <header class="mb-6">
      <h1 class="text-2xl font-semibold tracking-tight text-ink">結算</h1>
      <p class="mt-1 text-sm text-ink-muted">用最少的轉帳次數，讓每個人都結清</p>
    </header>

    <LoadError :error="error" @retry="refreshAll" />

    <div class="grid gap-4 lg:grid-cols-5">
      <section class="card flex flex-col p-5 lg:col-span-2" aria-labelledby="plan-title">
        <h2 id="plan-title" class="text-base font-semibold text-ink">結算建議</h2>
        <template v-if="transfers.length">
          <p class="mt-1 text-sm text-ink-muted">
            照下面 {{ transfers.length }} 筆轉帳付款，所有人就結清了。
          </p>
          <ol class="mt-4 space-y-2" aria-label="建議的轉帳">
            <li
              v-for="(transfer, index) in transfers"
              :key="index"
              :aria-label="`${nameOf(transfer.from)} 付給 ${nameOf(transfer.to)} ${formatMoney(transfer.amount)}`"
              class="flex items-center gap-2 rounded-xl bg-slate-50 px-3 py-2.5 text-sm"
            >
              <UserAvatar :user="transfer.from" size="sm" />
              <span class="font-medium text-ink">{{ nameOf(transfer.from) }}</span>
              <AppIcon name="arrow-right" :size="16" class="text-slate-400" />
              <UserAvatar :user="transfer.to" size="sm" />
              <span class="font-medium text-ink">{{ nameOf(transfer.to) }}</span>
              <span class="ml-auto font-semibold tabular-nums text-ink">{{ formatMoney(transfer.amount) }}</span>
            </li>
          </ol>
          <p v-if="plan.data.value && !plan.data.value.optimal" class="mt-3 text-xs text-ink-muted">
            參與的人數較多，這是接近最少次數的方案。
          </p>
          <div class="mt-auto pt-5">
            <button type="button" class="btn-primary w-full" @click="confirming = true">
              <AppIcon name="check" :size="16" />
              轉帳完成，記錄結算
            </button>
            <p class="mt-2 text-xs text-ink-muted">
              錢在 app 外轉帳；記錄後，這些轉帳會計入每個人的餘額。
            </p>
          </div>
        </template>
        <p v-else-if="plan.status.value !== 'pending'" class="mt-6 mb-4 text-center text-sm text-ink-muted">
          目前沒有人需要付款，大家都結清了。
        </p>
      </section>

      <section class="card overflow-hidden lg:col-span-3" aria-labelledby="balances-title">
        <h2 id="balances-title" class="px-5 pt-5 pb-3 text-base font-semibold text-ink">每個人的餘額</h2>
        <div class="overflow-x-auto">
          <table class="w-full text-sm">
            <thead class="border-y border-slate-100 bg-slate-50 text-xs text-ink-muted">
              <tr>
                <th scope="col" class="px-5 py-2 text-left font-medium">成員</th>
                <th scope="col" class="px-3 py-2 text-right font-medium">已付</th>
                <th scope="col" class="px-3 py-2 text-right font-medium">應分攤</th>
                <th scope="col" class="px-3 py-2 text-right font-medium">結算轉帳</th>
                <th scope="col" class="px-5 py-2 text-right font-medium">餘額</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-100">
              <tr v-for="row in rows" :key="row.user.id">
                <th scope="row" class="px-5 py-2.5 text-left font-medium text-ink">
                  <span class="flex items-center gap-2">
                    <UserAvatar :user="row.user" size="sm" />
                    {{ row.user.display_name }}{{ row.user.id === me ? '（我）' : '' }}
                    <span v-if="!row.is_member" class="text-xs font-normal text-ink-muted">（已離開）</span>
                  </span>
                </th>
                <td class="px-3 py-2.5 text-right tabular-nums">{{ formatMoney(row.paid, 'auto') }}</td>
                <td class="px-3 py-2.5 text-right tabular-nums">{{ formatMoney(row.owed, 'auto') }}</td>
                <td class="px-3 py-2.5 text-right tabular-nums">{{ formatMoney(row.transfers, 'auto') }}</td>
                <td class="px-5 py-2.5 text-right font-medium tabular-nums whitespace-nowrap">
                  <BalanceText :cents="row.balance" :subject="row.user.id === me ? '你' : ''" />
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <p class="px-5 py-3 text-xs text-ink-muted">
          餘額 = 已付 − 應分攤 + 結算轉帳。收入反過來算：收款的人替大家保管了這筆錢。
        </p>
      </section>
    </div>

    <section class="card mt-4 overflow-hidden" aria-labelledby="history-title">
      <h2 id="history-title" class="px-5 pt-5 pb-3 text-base font-semibold text-ink">結算紀錄</h2>
      <ul v-if="history.data.value.length" class="divide-y divide-slate-100 border-t border-slate-100">
        <li v-for="settlement in history.data.value" :key="settlement.id" class="px-5 py-3">
          <div class="flex flex-wrap items-center gap-2">
            <p class="text-sm text-ink">
              <span class="font-medium">{{ nameOf(settlement.created_by) }}</span>
              <span class="text-ink-muted"> 於 {{ dateOf(settlement.created_at) }} 記錄結算</span>
            </p>
            <button
              v-if="canUndo(settlement)"
              type="button"
              class="btn-ghost ml-auto text-xs!"
              @click="undoing = settlement"
            >
              <AppIcon name="undo" :size="14" />
              復原
            </button>
          </div>
          <ul class="mt-1.5 flex flex-wrap gap-x-4 gap-y-1 text-sm text-ink-muted">
            <li v-for="(transfer, index) in settlement.transfers" :key="index" class="tabular-nums">
              {{ nameOf(transfer.from) }} 付給 {{ nameOf(transfer.to) }} {{ formatMoney(transfer.amount) }}
            </li>
          </ul>
        </li>
      </ul>
      <p v-else class="border-t border-slate-100 px-5 py-8 text-center text-sm text-ink-muted">還沒有結算過</p>
    </section>

    <ConfirmDialog
      :open="confirming"
      title="記錄結算"
      :message="`確認上面 ${transfers.length} 筆轉帳都已經付清了嗎？記錄後，每個人的餘額會歸零。`"
      confirm-label="記錄結算"
      primary
      :busy="confirmBusy"
      @close="confirming = false"
      @confirm="confirm"
    />
    <ConfirmDialog
      :open="!!undoing"
      title="復原結算"
      message="要復原這次結算嗎？這些轉帳會從餘額中移除，欠款會回到結算前的狀態。"
      confirm-label="復原"
      :busy="undoBusy"
      @close="undoing = null"
      @confirm="undo"
    />
  </div>
</template>
