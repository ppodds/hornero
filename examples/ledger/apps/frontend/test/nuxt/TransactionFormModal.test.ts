import { mockNuxtImport, renderSuspended } from '@nuxt/test-utils/runtime'
import { cleanup, fireEvent, screen, within } from '@testing-library/vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import TransactionFormModal from '~/components/TransactionFormModal.vue'
import { ApiError } from '~/composables/useApi'
import type { Group, Transaction } from '~/composables/useApi'
import { today } from '~/utils/dates'
import { alice, bob, carol, categories, fakeApi, lastToast, logInAs, lunch, trip } from './api-mock'

const api = vi.hoisted(() => ({ current: undefined as unknown as ReturnType<typeof fakeApi> }))
mockNuxtImport('useApi', () => () => api.current)

beforeEach(() => {
  api.current = fakeApi()
  api.current.categories.list.mockResolvedValue(categories)
  logInAs(alice)
})

afterEach(() => {
  cleanup()
})

async function open(props: { transaction?: Transaction; group?: Group } = {}) {
  const onSaved = vi.fn()
  const onClose = vi.fn()
  await renderSuspended(TransactionFormModal, {
    props: { open: true, group: trip, onSaved, onClose, ...props },
  })
  return { onSaved, onClose }
}

const save = () => fireEvent.click(screen.getByRole('button', { name: '儲存' }))
const everyone = [{ user_id: 1 }, { user_id: 2 }, { user_id: 3 }]

describe('TransactionFormModal', () => {
  it('asks for an amount and a category before sending anything', async () => {
    await open()
    await save()
    screen.getByText('請輸入大於 0 的金額，最多兩位小數')
    screen.getByText('請選擇分類')
    expect(api.current.transactions.create).not.toHaveBeenCalled()
  })

  it.each([
    ['1.234', '請輸入大於 0 的金額，最多兩位小數'],
    ['1000000000.01', '金額不可超過 10 億'],
  ])('rejects the amount %j', async (amount, message) => {
    await open()
    await fireEvent.update(screen.getByLabelText('金額'), amount)
    await save()
    screen.getByText(message)
    expect(screen.getByLabelText('金額').getAttribute('aria-invalid')).toBe('true')
  })

  it('records it as paid by me and shared by everyone, unless told otherwise', async () => {
    api.current.transactions.create.mockResolvedValue({ ...lunch, id: 8 })
    const { onSaved, onClose } = await open()
    await fireEvent.update(screen.getByLabelText('金額'), '1,288.5')
    await fireEvent.click(await screen.findByRole('button', { name: '交通' }))
    await fireEvent.update(screen.getByLabelText(/備註/), '計程車')
    expect(screen.getByLabelText('付款人')).toHaveProperty('value', '1')
    await save()

    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.transactions.create).toHaveBeenCalledWith(1, {
      category_id: 2,
      amount: 128850,
      date: today(),
      note: '計程車',
      payer_id: 1,
      split: { method: 'equal', participants: everyone },
    })
    expect(onSaved).toHaveBeenCalled()
    expect(lastToast()?.message).toBe('已新增紀錄')
  })

  it('previews every share as the split is typed', async () => {
    await open()
    await fireEvent.update(screen.getByLabelText('金額'), '100')
    // Equally: the leftover cent goes to the lowest user id, as the API does it.
    expect(screen.getByTestId('share-1').textContent?.trim()).toBe('$33.34')
    expect(screen.getByTestId('share-3').textContent?.trim()).toBe('$33.33')

    await fireEvent.click(screen.getByRole('radio', { name: '依比例' }))
    const methods = screen.getByRole('radiogroup', { name: '分攤方式' })
    expect(within(methods).getByRole('radio', { name: '依比例' }).getAttribute('aria-checked')).toBe('true')
    expect(within(methods).getByRole('radio', { name: '平均分攤' }).getAttribute('aria-checked')).toBe('false')
    await fireEvent.update(screen.getByLabelText('Bob 的份數'), '2')
    expect(screen.getByTestId('share-1').textContent?.trim()).toBe('$25')
    expect(screen.getByTestId('share-2').textContent?.trim()).toBe('$50')

    await fireEvent.click(screen.getByRole('checkbox', { name: 'Carol' }))
    expect(screen.getByTestId('share-2').textContent?.trim()).toBe('$66.67')
    expect(screen.queryByTestId('share-3')).toBeNull()
  })

  it('sends an exact split only once it adds up', async () => {
    api.current.transactions.create.mockResolvedValue({ ...lunch, id: 8 })
    const { onClose } = await open()
    await fireEvent.update(screen.getByLabelText('金額'), '100')
    await fireEvent.click(await screen.findByRole('button', { name: '餐飲' }))
    await fireEvent.click(screen.getByRole('radio', { name: '指定金額' }))
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Carol' }))
    await fireEvent.update(screen.getByLabelText('Alice 的金額'), '30')
    await fireEvent.update(screen.getByLabelText('Bob 的金額'), '60')
    screen.getByText('尚未分配 $10')
    await save()
    screen.getByText(/各人金額合計 \$90，與總額 \$100 相差 \$10/)
    expect(api.current.transactions.create).not.toHaveBeenCalled()

    await fireEvent.click(screen.getByRole('button', { name: '剩餘的給 Bob' }))
    expect(screen.getByLabelText('Bob 的金額')).toHaveProperty('value', '70')
    await save()
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.transactions.create).toHaveBeenCalledWith(
      1,
      expect.objectContaining({
        split: { method: 'exact', participants: [{ user_id: 1, value: 3000 }, { user_id: 2, value: 7000 }] },
      }),
    )
  })

  it('records someone else as the payer', async () => {
    api.current.transactions.create.mockResolvedValue({ ...lunch, id: 8 })
    const { onClose } = await open()
    await fireEvent.update(screen.getByLabelText('金額'), '90')
    await fireEvent.click(await screen.findByRole('button', { name: '餐飲' }))
    await fireEvent.update(screen.getByLabelText('付款人'), '2')
    await save()
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.transactions.create).toHaveBeenCalledWith(1, expect.objectContaining({ payer_id: 2 }))
  })

  it('leaves who paid and who shares out of a group of one', async () => {
    const solo: Group = { ...trip, members: trip.members.slice(0, 1) }
    api.current.transactions.create.mockResolvedValue({ ...lunch, id: 8 })
    const { onClose } = await open({ group: solo })
    expect(screen.queryByLabelText('付款人')).toBeNull()
    expect(screen.queryByRole('radiogroup', { name: '分攤方式' })).toBeNull()
    await fireEvent.update(screen.getByLabelText('金額'), '10')
    await fireEvent.click(await screen.findByRole('button', { name: '餐飲' }))
    await save()
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.transactions.create).toHaveBeenCalledWith(
      1,
      expect.objectContaining({ payer_id: 1, split: { method: 'equal', participants: [{ user_id: 1 }] } }),
    )
  })

  it('offers the categories of the chosen side only', async () => {
    await open()
    await fireEvent.click(await screen.findByRole('button', { name: '交通' }))
    await fireEvent.click(screen.getByRole('radio', { name: '收入' }))

    expect(screen.queryByRole('button', { name: '交通' })).toBeNull()
    screen.getByRole('button', { name: '薪資' })
    // The expense category picked before does not ride along to the income side.
    await fireEvent.update(screen.getByLabelText('金額'), '100')
    await save()
    screen.getByText('請選擇分類')
  })

  it('shows a category deleted meanwhile next to the field and reloads the list', async () => {
    api.current.transactions.create.mockRejectedValue(
      new ApiError(422, {
        detail: 'validation failed',
        errors: [{ path: 'category_id', message: 'category 2 not found' }],
      }),
    )
    const { onClose } = await open()
    await fireEvent.update(screen.getByLabelText('金額'), '100')
    await fireEvent.click(await screen.findByRole('button', { name: '交通' }))
    api.current.categories.list.mockClear()
    await save()

    await screen.findByText('這個分類已不存在，請重新選擇')
    expect(api.current.categories.list).toHaveBeenCalled()
    expect(screen.getByRole('button', { name: '交通' }).getAttribute('aria-pressed')).toBe('false')
    expect(onClose).not.toHaveBeenCalled()
  })

  it('keeps the form open and explains when the API is down', async () => {
    api.current.transactions.create.mockRejectedValue(new ApiError(0, { detail: '無法連線到伺服器' }))
    const { onClose } = await open()
    await fireEvent.update(screen.getByLabelText('金額'), '100')
    await fireEvent.click(await screen.findByRole('button', { name: '餐飲' }))
    await save()

    await vi.waitFor(() => expect(lastToast()?.message).toContain('無法連線到 API'))
    expect(onClose).not.toHaveBeenCalled()
    expect(screen.getByLabelText('金額')).toHaveProperty('value', '100')
  })

  it('edits an existing transaction, split and all', async () => {
    const weighted: Transaction = {
      ...lunch,
      split_method: 'shares',
      shares: [
        { user: alice, value: 1, amount: 4017 },
        { user: bob, value: 2, amount: 8033 },
      ],
    }
    api.current.transactions.update.mockResolvedValue({ ...weighted, amount: 15000 })
    const { onClose } = await open({ transaction: weighted })
    screen.getByRole('heading', { name: '編輯紀錄' })
    expect(screen.getByLabelText('金額')).toHaveProperty('value', '120.5')
    expect(screen.getByLabelText(/備註/)).toHaveProperty('value', '午餐')
    expect(screen.getByRole('radio', { name: '依比例' }).getAttribute('aria-checked')).toBe('true')
    expect(screen.getByLabelText('Bob 的份數')).toHaveProperty('value', '2')
    expect(screen.getByRole('checkbox', { name: 'Carol' })).toHaveProperty('checked', false)

    await fireEvent.update(screen.getByLabelText('金額'), '150')
    await save()

    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.transactions.update).toHaveBeenCalledWith(1, 7, {
      category_id: 1,
      amount: 15000,
      date: '2026-12-06',
      note: '午餐',
      payer_id: 1,
      split: { method: 'shares', participants: [{ user_id: 1, value: 1 }, { user_id: 2, value: 2 }] },
    })
  })

  it('shows, without offering to change, what someone else recorded', async () => {
    logInAs(carol)
    await open({ transaction: lunch, group: { ...trip, my_role: 'member' } })
    screen.getByText('只有記錄者（Alice）或群組擁有者可以修改這筆紀錄。')
    expect(screen.queryByRole('button', { name: '儲存' })).toBeNull()
    expect(screen.queryByRole('button', { name: '刪除' })).toBeNull()
    // The fields sit in a disabled fieldset, which disables them all.
    expect(screen.getByLabelText('金額').closest('fieldset')).toHaveProperty('disabled', true)
  })

  it('lets the owner change what anyone recorded', async () => {
    await open({ transaction: { ...lunch, created_by: bob } })
    screen.getByRole('button', { name: '儲存' })
  })

  it('freezes a transaction that involves someone who left', async () => {
    const dave = { id: 4, username: 'dave', display_name: 'Dave' }
    await open({ transaction: { ...lunch, payer: dave } })
    screen.getByText('這筆紀錄牽涉到已離開群組的成員，無法再修改或刪除。')
    expect(screen.queryByRole('button', { name: '儲存' })).toBeNull()
    screen.getByRole('option', { name: 'Dave（已離開）' })
  })

  it('treats an edit of a deleted transaction as done', async () => {
    api.current.transactions.update.mockRejectedValue(new ApiError(404, { detail: 'transaction 7 not found' }))
    const { onSaved, onClose } = await open({ transaction: lunch })
    await save()

    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(onSaved).toHaveBeenCalled()
    expect(lastToast()?.message).toBe('這筆紀錄已經被刪除了')
  })

  it('deletes only on a second, confirming click', async () => {
    api.current.transactions.remove.mockResolvedValue(undefined)
    const { onClose } = await open({ transaction: lunch })
    await fireEvent.click(screen.getByRole('button', { name: '刪除' }))
    expect(api.current.transactions.remove).not.toHaveBeenCalled()

    await fireEvent.click(screen.getByRole('button', { name: '確定刪除？' }))
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled())
    expect(api.current.transactions.remove).toHaveBeenCalledWith(1, 7)
  })
})
