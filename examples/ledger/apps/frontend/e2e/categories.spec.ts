import { expect, listTotal, test } from './fixtures'

test('starts every group with the usual categories', async ({ page, me }) => {
  await page.goto(`/groups/${me.personal}/categories`)
  const expenses = page.getByRole('region', { name: /^支出分類/ })
  const incomes = page.getByRole('region', { name: /^收入分類/ })
  await expect(expenses.getByRole('listitem')).toHaveCount(8)
  await expect(incomes.getByRole('listitem')).toHaveCount(4)
  await expect(expenses.getByRole('listitem').filter({ hasText: '餐飲' })).toBeVisible()
})

test('creates, renames and deletes a category', async ({ page, me }) => {
  await page.goto(`/groups/${me.personal}/categories`)

  await page.getByRole('button', { name: '新增分類' }).click()
  const form = page.getByRole('dialog', { name: '新增分類' })
  await form.getByRole('radio', { name: '收入' }).click()
  await form.getByLabel('名稱').fill('紅包')
  await form.getByRole('button', { name: '💰' }).click()
  await form.getByRole('button', { name: '儲存' }).click()
  await expect(page.getByText('已新增分類')).toBeVisible()

  // It lands among the incomes, not the expenses.
  const incomes = page.getByRole('region', { name: /^收入分類/ })
  await expect(incomes.getByRole('listitem').filter({ hasText: '紅包' })).toBeVisible()
  await expect(page.getByRole('region', { name: /^支出分類/ }).getByText('紅包')).toHaveCount(0)

  await page.getByRole('button', { name: '編輯 紅包' }).click()
  const edit = page.getByRole('dialog', { name: '編輯分類' })
  await expect(edit.getByRole('radiogroup', { name: '類型' })).toHaveCount(0)
  await edit.getByLabel('名稱').fill('壓歲錢')
  await edit.getByRole('button', { name: '儲存' }).click()
  await expect(incomes.getByRole('listitem').filter({ hasText: '壓歲錢' })).toBeVisible()

  await page.getByRole('button', { name: '刪除 壓歲錢' }).click()
  await page.getByRole('dialog', { name: '刪除分類' }).getByRole('button', { name: '刪除' }).click()
  await expect(page.getByText('已刪除「壓歲錢」')).toBeVisible()
  await expect(incomes.getByRole('listitem').filter({ hasText: '壓歲錢' })).toHaveCount(0)
})

test('points out a name the side already has', async ({ page, me }) => {
  await page.goto(`/groups/${me.personal}/categories`)
  await page.getByRole('button', { name: '新增分類' }).click()
  const form = page.getByRole('dialog', { name: '新增分類' })
  await form.getByLabel('名稱').fill('交通')
  await form.getByRole('button', { name: '儲存' }).click()

  await expect(form.getByText('支出分類中已經有「交通」')).toBeVisible()
  await expect(form).toBeVisible()
})

test('keeps each group\'s categories to itself', async ({ page, me }) => {
  const trip = await me.createGroup('東京五日遊')
  await me.category(trip, '機票')
  await page.goto(`/groups/${me.personal}/categories`)
  await expect(page.getByText('機票')).toHaveCount(0)
  await page.goto(`/groups/${trip}/categories`)
  await expect(page.getByRole('listitem').filter({ hasText: '機票' })).toBeVisible()
})

test('keeps a category that still has transactions', async ({ page, me }) => {
  const food = await me.defaultCategory(me.personal)
  await me.transaction(me.personal, food, 500, '2026-11-10')
  await page.goto(`/groups/${me.personal}/categories`)

  await page.getByRole('button', { name: '刪除 餐飲' }).click()
  await page.getByRole('dialog', { name: '刪除分類' }).getByRole('button', { name: '刪除' }).click()
  await expect(page.getByText('「餐飲」底下還有紀錄')).toBeVisible()
  await expect(page.getByRole('listitem').filter({ hasText: '餐飲' })).toBeVisible()
})

test('links to the transactions of a category', async ({ page, me }) => {
  const food = await me.defaultCategory(me.personal)
  await me.transaction(me.personal, food, 500, '2026-11-10')
  await me.transaction(me.personal, food, 700, '2026-11-11')
  await page.goto(`/groups/${me.personal}/categories`)

  await page.getByRole('listitem').filter({ hasText: '餐飲' }).getByRole('link', { name: '查看紀錄' }).click()
  await expect(page).toHaveURL(new RegExp(`/groups/${me.personal}/transactions\\?.*category_id=${food.id}`))
  await expect(listTotal(page)).toHaveText('共 2 筆')
  await expect(page.getByLabel('分類')).toHaveValue(String(food.id))
})
