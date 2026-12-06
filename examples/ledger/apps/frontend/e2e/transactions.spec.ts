import type { Page } from '@playwright/test'
import { expect, listTotal, rows, test } from './fixtures'

/** The signed amounts of the rows that carry `text`, top to bottom. */
async function amounts(page: Page, text: string): Promise<string[]> {
  const texts = await rows(page, text).allInnerTexts()
  return texts.map((value) => value.match(/[−+]\$[\d,.]+/)?.[0] ?? '')
}

test('records, edits and deletes a transaction through the forms', async ({ page, me, tag }) => {
  const taxi = await me.category(me.personal, '計程車', 'expense', '🚕')
  await page.goto(`/groups/${me.personal}/transactions`)

  await page.getByRole('button', { name: '新增紀錄' }).click()
  const form = page.getByRole('dialog', { name: '新增紀錄' })
  // A ledger of one person asks nothing about who paid or shares.
  await expect(form.getByLabel('付款人')).toHaveCount(0)
  await form.getByLabel('金額').fill('88.5')
  await form.getByRole('button', { name: taxi.name }).click()
  await form.getByLabel(/備註/).fill(tag)
  await form.getByRole('button', { name: '儲存' }).click()

  await expect(page.getByText('已新增紀錄')).toBeVisible()
  await expect(form).toBeHidden()
  const row = rows(page, tag)
  await expect(row).toHaveCount(1)
  await expect(row).toContainText(taxi.name)
  await expect(row).toContainText('−$88.5')

  // The row itself opens the form for editing.
  await row.getByRole('button', { name: `編輯 ${taxi.name} −$88.5` }).click()
  const edit = page.getByRole('dialog', { name: '編輯紀錄' })
  await expect(edit.getByLabel('金額')).toHaveValue('88.5')
  await edit.getByLabel('金額').fill('120')
  await edit.getByRole('button', { name: '儲存' }).click()
  await expect(page.getByText('已更新紀錄')).toBeVisible()
  await expect(row).toContainText('−$120')

  await row.getByRole('button', { name: '刪除', exact: true }).click()
  await page.getByRole('dialog', { name: '刪除紀錄' }).getByRole('button', { name: '刪除' }).click()
  await expect(page.getByText('已刪除紀錄')).toBeVisible()
  await expect(row).toHaveCount(0)
})

test('explains what is missing before anything is sent', async ({ page, me }) => {
  await page.goto(`/groups/${me.personal}/transactions`)
  await page.getByRole('button', { name: '新增紀錄' }).click()
  const form = page.getByRole('dialog', { name: '新增紀錄' })
  await form.getByRole('button', { name: '儲存' }).click()

  await expect(form.getByText('請輸入大於 0 的金額，最多兩位小數')).toBeVisible()
  await expect(form.getByText('請選擇分類')).toBeVisible()
  await expect(form.getByLabel('金額')).toHaveAttribute('aria-invalid', 'true')
  // Escape closes the dialog, as the close button does.
  await page.keyboard.press('Escape')
  await expect(form).toBeHidden()
})

test('splits a bill among the members of a group', async ({ page, me, someone, tag }) => {
  const { person: bob, page: bobPage } = await someone('Bob')
  const { person: carol, page: carolPage } = await someone('Carol')
  const group = await me.groupWith('東京五日遊', bob, carol)
  await page.goto(`/groups/${group}/transactions`)

  await page.getByRole('button', { name: '新增紀錄' }).click()
  const form = page.getByRole('dialog', { name: '新增紀錄' })
  await form.getByLabel('金額').fill('1000')
  await form.getByRole('button', { name: '餐飲' }).click()
  await form.getByLabel(/備註/).fill(tag)
  await form.getByLabel('付款人').selectOption({ label: 'Bob' })
  await form.getByRole('radio', { name: '指定金額' }).click()
  await form.getByLabel('Alice 的金額').fill('500')
  await form.getByLabel('Bob 的金額').fill('200')
  await expect(form.getByText('尚未分配 $300')).toBeVisible()
  await form.getByRole('button', { name: '剩餘的給 Carol' }).click()
  await expect(form.getByText('已全部分配')).toBeVisible()
  await form.getByRole('button', { name: '儲存' }).click()

  const row = rows(page, tag)
  await expect(row).toContainText('Bob付款')
  await expect(row).toContainText('我的份額 $500')

  // Bob sees the same transaction, from his side.
  await bobPage.goto(`/groups/${group}/transactions`)
  await expect(rows(bobPage, tag)).toContainText('我付款')
  await expect(rows(bobPage, tag)).toContainText('我的份額 $200')

  // Carol did not record it, and is not the owner: she can look, not change.
  await carolPage.goto(`/groups/${group}/transactions`)
  await rows(carolPage, tag).getByRole('button', { name: /^編輯 餐飲/ }).click()
  const view = carolPage.getByRole('dialog', { name: '紀錄內容' })
  await expect(view.getByText('只有記錄者（Alice）或群組擁有者可以修改這筆紀錄。')).toBeVisible()
  await expect(view.getByRole('button', { name: '儲存' })).toHaveCount(0)
})

test('keeps the filters in the URL, through a reload', async ({ page, me }) => {
  const group = me.personal
  const food = await me.category(group, '外食')
  const pay = await me.category(group, '兼職', 'income')
  await me.transaction(group, food, 300, '2026-11-02', { note: '午餐' })
  await me.transaction(group, food, 100, '2026-11-03', { note: '早餐' })
  await me.transaction(group, pay, 5000, '2026-11-05', { note: '家教' })

  await page.goto(`/groups/${group}/transactions`)
  await page.getByLabel('期間').selectOption('all')
  await expect(listTotal(page)).toHaveText('共 3 筆')
  await page.getByLabel('搜尋備註').fill('餐')
  await expect(listTotal(page)).toHaveText('共 2 筆')
  await expect(page).toHaveURL(/[?&]q=/)

  await page.getByLabel('搜尋備註').fill('')
  await page.getByRole('radiogroup', { name: '類型' }).getByRole('radio', { name: '收入' }).click()
  await expect(listTotal(page)).toHaveText('共 1 筆')
  await expect(page).toHaveURL(/[?&]kind=income/)

  await page.reload()
  await expect(listTotal(page)).toHaveText('共 1 筆')
  await expect(page.getByRole('radio', { name: '收入' })).toHaveAttribute('aria-checked', 'true')
  await expect(rows(page, '家教')).toContainText('+$50')

  await page.getByRole('button', { name: '清除篩選' }).first().click()
  await expect(page).not.toHaveURL(/[?&]kind=/)
})

test('sorts and pages the list', async ({ page, me }) => {
  const group = me.personal
  const food = await me.defaultCategory(group)
  for (let day = 1; day <= 12; day++) {
    await me.transaction(group, food, day * 100, `2026-10-${String(day).padStart(2, '0')}`, { note: 'sorted' })
  }

  await page.goto(`/groups/${group}/transactions?range=all&sort=-amount&per_page=10`)
  await expect(listTotal(page)).toHaveText('共 12 筆')
  await expect(rows(page, 'sorted')).toHaveCount(10)
  expect(await amounts(page, 'sorted')).toEqual(
    ['−$12', '−$11', '−$10', '−$9', '−$8', '−$7', '−$6', '−$5', '−$4', '−$3'],
  )

  await page.getByRole('button', { name: '下一頁' }).click()
  await expect(page).toHaveURL(/[?&]page=2/)
  await expect(rows(page, 'sorted')).toHaveCount(2)
  expect(await amounts(page, 'sorted')).toEqual(['−$2', '−$1'])

  await page.getByLabel('排序').selectOption('amount')
  await expect(page).not.toHaveURL(/[?&]page=2/)
  await expect(rows(page, 'sorted')).toHaveCount(10)
  expect((await amounts(page, 'sorted')).slice(0, 3)).toEqual(['−$1', '−$2', '−$3'])
})
