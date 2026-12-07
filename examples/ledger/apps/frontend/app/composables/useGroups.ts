import type { Group, GroupSummary } from './useApi'

/** The caller's groups, with their balance in each; shared by the switcher and the group list. */
export function useGroups() {
  const api = useApi()
  return useAsyncData('groups', () => api.groups.list(), {
    default: (): GroupSummary[] => [],
  })
}

/** The group in the URL (`/groups/:groupId/...`), or `null` outside one. */
export function useGroupId() {
  const route = useRoute()
  return computed(() => {
    const id = Number(route.params.groupId)
    return Number.isInteger(id) && id > 0 ? id : null
  })
}

/**
 * A group with its members, the caller's role and the caller's membership: what every page of
 * a group needs to know who may do what. Shared under one key per group.
 */
export function useGroup(groupId: MaybeRefOrGetter<number>) {
  const api = useApi()
  const { user } = useAuth()
  const data = useAsyncData(
    () => `group-${toValue(groupId)}`,
    () => api.groups.get(toValue(groupId)),
  )
  const group = computed<Group | undefined>(() => data.data.value ?? undefined)
  const members = computed(() => group.value?.members ?? [])
  const isOwner = computed(() => group.value?.my_role === 'owner')
  const memberIds = computed(() => new Set(members.value.map((member) => member.user.id)))
  return { ...data, group, members, isOwner, memberIds, me: computed(() => user.value?.id) }
}
