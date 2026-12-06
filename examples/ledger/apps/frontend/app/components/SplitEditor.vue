<script setup lang="ts">
import type { SplitMethod, UserRef } from '~/composables/useApi'
import type { SplitDraft } from '~/utils/split'

/**
 * Who shares a transaction, and how: everyone equally, an amount each, or in proportion to a
 * weight each. Every share is worked out as it is typed, with the same arithmetic as the API, so
 * what is shown is what will be saved.
 */
const props = defineProps<{
  /** Who may be in the split: the group's members, in display order. */
  people: UserRef[]
  /** The transaction's amount in cents; `null` while the amount field is not a valid amount. */
  amount: number | null
  /** Show the problems of the split: set once the user has tried to save. */
  showErrors?: boolean
}>()
const draft = defineModel<SplitDraft>({ required: true })
const id = useId()

const order = computed(() => props.people.map((person) => person.id))
const parts = computed(() => draftParts(draft.value, order.value))
const result = computed(() => (props.amount == null ? null : split(props.amount, draft.value.method, parts.value)))

/** Each included person's share in cents, once the split adds up. */
const shares = computed(() => {
  const value = result.value
  return value?.ok ? new Map(value.shares.map((share) => [share.user_id, share.amount])) : new Map<number, number>()
})

/** Problems by user id (`participants[i]` is the i-th included person), and the split's own. */
const problems = computed(() => {
  const byUser = new Map<number, string>()
  let overall = ''
  const value = result.value
  if (value && !value.ok) {
    for (const problem of value.errors) {
      const index = /^participants\[(\d+)\]/.exec(problem.path)?.[1]
      if (index != null) {
        const userId = parts.value[Number(index)]?.user_id
        if (userId != null && !byUser.has(userId)) byUser.set(userId, problem.message)
      } else if (!overall) {
        overall = problem.message
      }
    }
  }
  return { byUser, overall }
})

/** For an exact split: how much of the amount is still to be given to someone. */
const unassigned = computed(() => {
  if (draft.value.method !== 'exact' || props.amount == null) return null
  const given = parts.value.reduce((sum, part) => sum + (part.value ?? 0), 0)
  return props.amount - given
})

const methods: { value: SplitMethod; label: string }[] = [
  { value: 'equal', label: METHOD_LABELS.equal },
  { value: 'exact', label: METHOD_LABELS.exact },
  { value: 'shares', label: METHOD_LABELS.shares },
]

const method = computed({
  get: () => draft.value.method,
  set: (value: SplitMethod) => (draft.value = { ...draft.value, method: value }),
})

function toggle(userId: number, on: boolean) {
  const included = on
    ? [...draft.value.included, userId]
    : draft.value.included.filter((id) => id !== userId)
  const weights = { ...draft.value.weights }
  if (on && !weights[userId]) weights[userId] = '1'
  draft.value = { ...draft.value, included, weights }
}

function setValue(userId: number, text: string) {
  const key = draft.value.method === 'exact' ? 'amounts' : 'weights'
  draft.value = { ...draft.value, [key]: { ...draft.value[key], [userId]: text } }
}

const allIncluded = computed(() => order.value.every((userId) => draft.value.included.includes(userId)))
function includeAll() {
  draft.value = {
    ...draft.value,
    included: [...order.value],
    weights: { ...Object.fromEntries(order.value.map((userId) => [userId, '1'])), ...draft.value.weights },
  }
}

/** For an exact split: give whatever is unassigned to this person. */
function giveRest(userId: number) {
  if (unassigned.value == null || unassigned.value <= 0) return
  const current = parts.value.find((part) => part.user_id === userId)?.value ?? 0
  setValue(userId, centsToInput(current + unassigned.value))
}

const summary = computed(() => {
  const count = parts.value.length
  if (count === 0) return ''
  if (draft.value.method === 'equal') {
    return props.amount == null ? `${count} 人平均分攤` : `${count} 人平均分攤，每人約 ${formatMoney(Math.round(props.amount / count))}`
  }
  if (draft.value.method === 'shares') {
    const total = parts.value.reduce((sum, part) => sum + (part.value ?? 0), 0)
    return `${count} 人，共 ${total} 份`
  }
  const left = unassigned.value
  if (left == null) return ''
  if (left > 0) return `尚未分配 ${formatMoney(left)}`
  if (left < 0) return `超出總額 ${formatMoney(-left)}`
  return '已全部分配'
})
</script>

<template>
  <fieldset :aria-describedby="`${id}-summary`">
    <legend class="field-label">分攤方式</legend>
    <SegmentedControl v-model="method" label="分攤方式" :options="methods" />

    <ul class="mt-3 divide-y divide-slate-100 rounded-xl ring-1 ring-slate-200">
      <li v-for="person in people" :key="person.id" class="px-3 py-2">
        <div class="flex items-center gap-3">
          <input
            :id="`${id}-in-${person.id}`"
            type="checkbox"
            class="size-4 rounded accent-slate-900"
            :checked="draft.included.includes(person.id)"
            @change="toggle(person.id, ($event.target as HTMLInputElement).checked)"
          >
          <label :for="`${id}-in-${person.id}`" class="flex min-w-0 flex-1 items-center gap-2 text-sm text-ink">
            <UserAvatar :user="person" size="sm" />
            <span class="truncate">{{ person.display_name }}</span>
          </label>
          <template v-if="draft.included.includes(person.id)">
            <div v-if="draft.method === 'exact'" class="relative w-28">
              <span class="pointer-events-none absolute inset-y-0 left-2.5 grid place-items-center text-sm text-slate-400">$</span>
              <input
                type="text"
                inputmode="decimal"
                autocomplete="off"
                placeholder="0"
                class="input py-1! pl-6! text-right tabular-nums"
                :aria-label="`${person.display_name} 的金額`"
                :aria-invalid="showErrors && problems.byUser.has(person.id)"
                :value="draft.amounts[person.id] ?? ''"
                @input="setValue(person.id, ($event.target as HTMLInputElement).value)"
              >
            </div>
            <div v-else-if="draft.method === 'shares'" class="flex items-center gap-1.5">
              <input
                type="text"
                inputmode="numeric"
                autocomplete="off"
                class="input w-16 py-1! text-right tabular-nums"
                :aria-label="`${person.display_name} 的份數`"
                :aria-invalid="showErrors && problems.byUser.has(person.id)"
                :value="draft.weights[person.id] ?? ''"
                @input="setValue(person.id, ($event.target as HTMLInputElement).value)"
              >
              <span class="text-xs text-ink-muted">份</span>
            </div>
            <span
              v-if="draft.method !== 'exact'"
              class="w-20 text-right text-sm tabular-nums text-ink"
              :data-testid="`share-${person.id}`"
            >
              {{ shares.has(person.id) ? formatMoney(shares.get(person.id)!) : '—' }}
            </span>
          </template>
          <span v-else class="text-xs text-ink-muted">不分攤</span>
        </div>
        <p v-if="showErrors && problems.byUser.get(person.id)" class="field-error pl-7">
          {{ problems.byUser.get(person.id) }}
        </p>
      </li>
    </ul>

    <div class="mt-2 flex flex-wrap items-center justify-between gap-2 text-xs">
      <p :id="`${id}-summary`" class="text-ink-muted" :class="{ 'text-bad-ink!': unassigned != null && unassigned !== 0 && showErrors }" role="status">
        {{ summary }}
      </p>
      <div class="flex gap-3">
        <button
          v-if="draft.method === 'exact' && unassigned != null && unassigned > 0 && parts.length"
          type="button"
          class="font-medium text-blue-700 hover:underline"
          @click="giveRest(parts[parts.length - 1]!.user_id)"
        >
          剩餘的給 {{ people.find((person) => person.id === parts[parts.length - 1]!.user_id)?.display_name }}
        </button>
        <button v-if="!allIncluded" type="button" class="font-medium text-blue-700 hover:underline" @click="includeAll">
          全部成員
        </button>
      </div>
    </div>
    <p v-if="showErrors && problems.overall" class="field-error">{{ problems.overall }}</p>
  </fieldset>
</template>
