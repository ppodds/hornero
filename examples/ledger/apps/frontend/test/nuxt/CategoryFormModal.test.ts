import { mockNuxtImport, renderSuspended } from '@nuxt/test-utils/runtime'
import { cleanup, fireEvent, screen } from '@testing-library/vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import CategoryFormModal from '~/components/CategoryFormModal.vue'
import { ApiError } from '~/composables/useApi'
import { categories, fakeApi, lastToast } from './api-mock'

const api = vi.hoisted(() => ({ current: undefined as unknown as ReturnType<typeof fakeApi> }))
mockNuxtImport('useApi', () => () => api.current)

beforeEach(() => {
  api.current = fakeApi()
})

afterEach(() => {
  cleanup()
})

async function open(props: Record<string, unknown> = {}) {
  const onSaved = vi.fn()
  const onClose = vi.fn()
  await renderSuspended(CategoryFormModal, {
    props: { open: true, groupId: 1, onSaved, onClose, ...props },
  })
  return { onSaved, onClose }
}

const save = () => fireEvent.click(screen.getByRole('button', { name: '儲存' }))

describe('CategoryFormModal', () => {
  it('needs a name of at most 30 characters', async () => {
    await open()
    await fireEvent.update(screen.getByLabelText('名稱'), '   ')
    await save()
    screen.getByText('請輸入名稱')

    // Characters, not UTF-16 units: 30 emoji are 60 units and still fit, as the API counts.
    await fireEvent.update(screen.getByLabelText('名稱'), '🍜'.repeat(31))
    await save()
    screen.getByText('名稱最多 30 個字')
    expect(api.current.categories.create).not.toHaveBeenCalled()

    api.current.categories.create.mockResolvedValue({ ...categories[0], id: 9 })
    await fireEvent.update(screen.getByLabelText('名稱'), '🍜'.repeat(30))
    await save()
    await vi.waitFor(() => expect(api.current.categories.create).toHaveBeenCalled())
  })

  it('creates the category with its side, icon and color', async () => {
    api.current.categories.create.mockResolvedValue({ id: 9, group_id: 1, name: '獎金', kind: 'income', color: '#22c55e', icon: '💰' })
    const { onSaved, onClose } = await open()
    await fireEvent.click(screen.getByRole('radio', { name: '收入' }))
    await fireEvent.update(screen.getByLabelText('名稱'), '  獎金 ')
    await fireEvent.click(screen.getByRole('button', { name: '💰' }))
    await fireEvent.click(screen.getByRole('button', { name: '顏色 #22c55e' }))
    await save()

    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.categories.create).toHaveBeenCalledWith(1, {
      name: '獎金',
      kind: 'income',
      color: '#22c55e',
      icon: '💰',
    })
    expect(onSaved).toHaveBeenCalled()
    expect(lastToast()?.message).toBe('已新增分類')
  })

  it('shows a taken name next to the name field', async () => {
    api.current.categories.create.mockRejectedValue(
      new ApiError(409, { detail: 'a category of this kind is already named "交通"' }),
    )
    const { onClose } = await open()
    await fireEvent.update(screen.getByLabelText('名稱'), '交通')
    await save()

    await screen.findByText('支出分類中已經有「交通」')
    expect(onClose).not.toHaveBeenCalled()
  })

  it('edits the name, icon and color but never the side', async () => {
    const food = categories[0]!
    api.current.categories.update.mockResolvedValue({ ...food, name: '外食' })
    const { onClose } = await open({ category: food })
    expect(screen.queryByRole('radiogroup', { name: '類型' })).toBeNull()
    expect(screen.getByLabelText('名稱')).toHaveProperty('value', '餐飲')

    await fireEvent.update(screen.getByLabelText('名稱'), '外食')
    await save()

    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.categories.update).toHaveBeenCalledWith(1, 1, {
      name: '外食',
      color: '#f97316',
      icon: '🍜',
    })
  })
})
