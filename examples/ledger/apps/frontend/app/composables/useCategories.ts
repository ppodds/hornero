import type { Category, Kind } from './useApi'

/**
 * A group's categories, fetched once and shared by every component under the same key: forms,
 * lists and badges all read the same list, and one `refresh` updates them all.
 */
export function useCategories(groupId: MaybeRefOrGetter<number>) {
  const api = useApi()
  const { data, refresh, status, error } = useAsyncData(
    () => `categories-${toValue(groupId)}`,
    () => api.categories.list(toValue(groupId)),
    { default: (): Category[] => [] },
  )

  const byId = computed(() => new Map(data.value.map((category) => [category.id, category])))

  function ofKind(kind: Kind): Category[] {
    return data.value.filter((category) => category.kind === kind)
  }

  return { categories: data, byId, ofKind, refresh, status, error }
}
