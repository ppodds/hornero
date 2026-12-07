import { expect, listTotal, test } from './fixtures'
import { shiftMonth } from '../app/utils/dates'

/** A month away from today's, whose next month is not today's either. */
const MONTH = '2030-05'

test('sums up a month in tiles, a trend and a breakdown', async ({ page, me }) => {
  const group = me.personal
  const pay = await me.defaultCategory(group, '薪資')
  const taxi = await me.defaultCategory(group, '交通')
  const food = await me.defaultCategory(group, '餐飲')
  await me.transaction(group, pay, 5_200_000, `${MONTH}-05`)
  await me.transaction(group, taxi, 128_850, `${MONTH}-06`)
  await me.transaction(group, food, 30_000, `${MONTH}-07`)

  await page.goto(`/groups/${group}?month=${MONTH}`)
  await expect(page.getByRole('group', { name: '收入' })).toContainText('$52,000')
  await expect(page.getByRole('group', { name: '支出' })).toContainText('$1,588.5')
  await expect(page.getByRole('group', { name: '結餘' })).toContainText('$50,411.5')
  await expect(page.getByRole('group', { name: '結餘' })).toContainText('共 3 筆紀錄')

  // Every chart has a table view with the same numbers.
  const trend = page.getByRole('region', { name: '近 6 個月收支' })
  await trend.getByRole('radio', { name: '表格' }).click()
  const latest = trend.getByRole('row').last()
  await expect(latest).toContainText('$52,000')
  await expect(latest).toContainText('$1,588.5')
  await expect(latest).toContainText('$50,411.5')

  const expenses = page.getByRole('region', { name: '支出分類' })
  const top = expenses.getByRole('link').first()
  await expect(top).toHaveAccessibleName('交通：$1,288.5，占支出 81%，1 筆')

  // A category of the breakdown opens its transactions of the month.
  await top.click()
  await expect(page).toHaveURL(new RegExp(`/groups/${group}/transactions\\?.*category_id=${taxi.id}`))
  await expect(listTotal(page)).toHaveText('共 1 筆')
})

test('steps through the months', async ({ page, me }) => {
  const pay = await me.defaultCategory(me.personal, '薪資')
  await me.transaction(me.personal, pay, 100_000, `${MONTH}-15`)

  await page.goto(`/groups/${me.personal}?month=${MONTH}`)
  await expect(page.getByRole('group', { name: '收入' })).toContainText('$1,000')

  await page.getByRole('button', { name: '下個月' }).click()
  await expect(page).toHaveURL(new RegExp(`month=${shiftMonth(MONTH, 1)}`))
  await expect(page.getByRole('group', { name: '收入' })).toContainText('$0')
  await expect(page.getByText('這個月還沒有任何紀錄')).toBeVisible()

  await page.getByRole('button', { name: '上個月' }).click()
  await expect(page).toHaveURL(new RegExp(`month=${MONTH}`))
  await expect(page.getByRole('group', { name: '收入' })).toContainText('$1,000')
})

test('counts the whole group, and says where the viewer stands', async ({ page, me, someone }) => {
  const { person: bob } = await someone('Bob')
  const group = await me.groupWith('室友', bob)
  const food = await me.defaultCategory(group)
  await me.transaction(group, food, 60_000, `${MONTH}-03`)
  await bob.transaction(group, food, 20_000, `${MONTH}-04`)

  await page.goto(`/groups/${group}?month=${MONTH}`)
  // The group's spending, whoever paid: 600 + 200.
  await expect(page.getByRole('group', { name: '支出' })).toContainText('$800')
  // Alice paid 600 of it and owes 400: Bob owes her 200.
  await expect(page.getByRole('link', { name: /你應收 \$200/ })).toBeVisible()
})
