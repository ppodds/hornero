import type { Page } from '@playwright/test'
import { expect, test } from './fixtures'

/** The suggested transfers, as `from → to amount` lines. */
function plan(page: Page) {
  return page.getByRole('list', { name: '建議的轉帳' }).getByRole('listitem')
}

function balanceOf(page: Page, name: string) {
  return page.getByRole('region', { name: '每個人的餘額' }).getByRole('row').filter({ hasText: name })
}

test('settles up with the fewest transfers, and undoes it', async ({ page, me, someone }) => {
  const { person: bob } = await someone('Bob')
  const { person: carol } = await someone('Carol')
  const group = await me.groupWith('東京五日遊', bob, carol)
  const food = await me.defaultCategory(group)
  // Alice pays a 900 dinner for the three of them: +600, Bob −300, Carol −300.
  await me.transaction(group, food, 90_000, '2026-12-01')
  // Bob pays 300 for Carol's ticket: Bob 0, Carol −600.
  await bob.transaction(group, food, 30_000, '2026-12-02', {
    split: { method: 'exact', participants: [{ user_id: carol.id, value: 30_000 }] },
  })

  await page.goto(`/groups/${group}/settle`)
  await expect(balanceOf(page, 'Alice')).toContainText('你應收 $600')
  await expect(balanceOf(page, 'Bob')).toContainText('已結清')
  await expect(balanceOf(page, 'Carol')).toContainText('應付 $600')
  // Bob is even: one transfer settles everyone, not two.
  await expect(plan(page)).toHaveCount(1)
  await expect(plan(page)).toHaveAccessibleName('Carol 付給 我 $600')

  await page.getByRole('button', { name: '轉帳完成，記錄結算' }).click()
  await page.getByRole('dialog', { name: '記錄結算' }).getByRole('button', { name: '記錄結算' }).click()
  await expect(page.getByText('已記錄結算，共 1 筆轉帳')).toBeVisible()
  await expect(page.getByText('目前沒有人需要付款，大家都結清了。')).toBeVisible()
  await expect(balanceOf(page, 'Carol')).toContainText('已結清')
  const history = page.getByRole('region', { name: '結算紀錄' })
  await expect(history).toContainText('Carol 付給 我 $600')

  // A record changed after the settlement is owed again (records stay editable).
  await me.transaction(group, food, 30_000, '2026-12-03')
  await page.reload()
  await expect(balanceOf(page, 'Alice')).toContainText('你應收 $200')
  await expect(plan(page)).toHaveCount(2)

  // Undoing the settlement brings back what it evened out.
  await history.getByRole('button', { name: '復原' }).click()
  await page.getByRole('dialog', { name: '復原結算' }).getByRole('button', { name: '復原' }).click()
  await expect(page.getByText('已復原這次結算')).toBeVisible()
  await expect(balanceOf(page, 'Alice')).toContainText('你應收 $800')
  await expect(history).toContainText('還沒有結算過')
})

test('refuses a plan the books have moved past', async ({ me, someone }) => {
  const { person: bob, page: bobPage } = await someone('Bob')
  const group = await me.groupWith('室友', bob)
  const food = await me.defaultCategory(group)
  await me.transaction(group, food, 10_000, '2026-12-01')

  await bobPage.goto(`/groups/${group}/settle`)
  await expect(plan(bobPage)).toContainText('$50')
  // Alice records something while Bob is looking at the plan.
  await me.transaction(group, food, 10_000, '2026-12-02')

  await bobPage.getByRole('button', { name: '轉帳完成，記錄結算' }).click()
  await bobPage.getByRole('dialog', { name: '記錄結算' }).getByRole('button', { name: '記錄結算' }).click()
  await expect(bobPage.getByText('帳目在你檢視之後有變動，已更新結算建議，請再確認一次')).toBeVisible()
  await expect(plan(bobPage)).toContainText('$100')
})

test('lets only who confirmed a settlement, or the owner, undo it', async ({ me, someone }) => {
  const { person: bob } = await someone('Bob')
  const { person: carol, page: carolPage } = await someone('Carol')
  const group = await me.groupWith('露營', bob, carol)
  await bob.transaction(group, await bob.defaultCategory(group), 30_000, '2026-12-01')
  const current = await (await bob.request.get(`/api/groups/${group}/settlement-plan`)).json()
  expect((await bob.request.post(`/api/groups/${group}/settlements`, { data: { revision: current.revision } })).status()).toBe(201)

  await carolPage.goto(`/groups/${group}/settle`)
  const history = carolPage.getByRole('region', { name: '結算紀錄' })
  await expect(history).toContainText('Bob 於')
  await expect(history.getByRole('button', { name: '復原' })).toHaveCount(0)
})
