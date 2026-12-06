import { PASSWORD, expect, test } from './fixtures'

test('creates a group and brings a friend in through an invite link', async ({ page, me, someone, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'])
  await page.goto('/')
  await page.getByRole('button', { name: '建立群組' }).click()
  const form = page.getByRole('dialog', { name: '建立群組' })
  await form.getByLabel('群組名稱').fill('東京五日遊')
  await form.getByRole('button', { name: '建立' }).click()

  // A new group opens on its members, to invite people.
  await expect(page).toHaveURL(/\/groups\/\d+\/members$/)
  await page.getByRole('button', { name: '產生邀請連結' }).click()
  const link = await page.getByLabel('邀請連結').inputValue()
  expect(link).toMatch(/\/invite\/[A-Za-z0-9_-]+$/)
  await page.getByRole('button', { name: '複製' }).click()
  await expect(page.getByText('已複製邀請連結')).toBeVisible()
  await expect(page.getByText(/Alice 建立 · .* 到期/)).toBeVisible()

  const { page: bob } = await someone('Bob')
  await bob.goto(new URL(link).pathname)
  await expect(bob.getByText('Alice 邀請你加入')).toBeVisible()
  await expect(bob.getByRole('heading', { name: '東京五日遊' })).toBeVisible()
  await bob.getByRole('button', { name: '加入群組' }).click()
  await expect(bob.getByRole('heading', { level: 1, name: '東京五日遊' })).toBeVisible()
  await expect(bob.getByText('已加入「東京五日遊」')).toBeVisible()

  // Opening the link again says so, instead of joining twice.
  await bob.goto(new URL(link).pathname)
  await expect(bob.getByText('你已經是這個群組的成員。')).toBeVisible()

  await page.reload()
  const members = page.getByRole('region', { name: '成員列表' })
  await expect(members.getByRole('listitem')).toHaveCount(2)
  await expect(members.getByRole('listitem').filter({ hasText: 'Bob' })).toBeVisible()
  expect(me.name).toBe('Alice')
})

test('takes a visitor from an invite, through signing up, into the group', async ({ me, browser, baseURL, tag }) => {
  const group = await me.createGroup('室友')
  const code = await me.invite(group)

  const context = await browser.newContext({ baseURL })
  const page = await context.newPage()
  await page.goto(`/invite/${code}`)
  await expect(page).toHaveURL(/\/login\?redirect=/)
  await page.getByRole('link', { name: '註冊' }).click()
  await expect(page.getByRole('heading', { name: '建立帳號' })).toBeVisible()
  await page.getByLabel('使用者名稱').fill(`carol_${tag}`)
  await page.getByLabel('顯示名稱').fill('Carol')
  await page.getByLabel('密碼').fill(PASSWORD)
  await page.getByRole('button', { name: '註冊' }).click()

  await expect(page).toHaveURL(new RegExp(`/invite/${code}$`))
  await page.getByRole('button', { name: '加入群組' }).click()
  await expect(page).toHaveURL(new RegExp(`/groups/${group}$`))
  await context.close()
})

test('turns away a revoked invite', async ({ page, me, someone }) => {
  const group = await me.createGroup('讀書會')
  const code = await me.invite(group)
  await page.goto(`/groups/${group}/members`)
  await page.getByRole('button', { name: '撤銷' }).click()
  await expect(page.getByText('已撤銷邀請')).toBeVisible()

  const { page: bob } = await someone('Bob')
  await bob.goto('/')
  // Pasting the code is the same as opening the link.
  await bob.getByLabel('邀請連結或邀請碼').fill(code)
  await bob.getByRole('button', { name: '前往' }).click()
  await expect(bob.getByRole('heading', { name: '邀請連結無效' })).toBeVisible()
})

test('lets nobody leave owing money, and lets the settled go', async ({ page, me, someone }) => {
  const { person: bob, page: bobPage } = await someone('Bob')
  const { person: carol } = await someone('Carol')
  const group = await me.groupWith('露營', bob, carol)
  // Alice pays 300 for the three of them: Bob and Carol owe her 100 each.
  await me.transaction(group, await me.defaultCategory(group), 30000, '2026-12-01')

  await page.goto(`/groups/${group}/members`)
  await page.getByRole('button', { name: '移除 Carol' }).click()
  await page.getByRole('dialog', { name: '移除成員' }).getByRole('button', { name: '移除' }).click()
  await expect(page.getByText('Carol還有未結清的款項，請先到「結算」結清')).toBeVisible()

  // Settled up, Bob may leave.
  const plan = await (await me.request.get(`/api/groups/${group}/settlement-plan`)).json()
  await me.request.post(`/api/groups/${group}/settlements`, { data: { revision: plan.revision } })
  await bobPage.goto(`/groups/${group}/members`)
  await bobPage.getByRole('button', { name: '退出群組' }).click()
  await bobPage.getByRole('dialog', { name: '退出群組' }).getByRole('button', { name: '退出' }).click()
  await expect(bobPage).toHaveURL(/\/$/)
  await expect(bobPage.getByRole('list', { name: '群組' }).getByText('露營')).toHaveCount(0)

  // The owner removes Carol, and then deletes the group.
  await page.getByRole('button', { name: '移除 Carol' }).click()
  await page.getByRole('dialog', { name: '移除成員' }).getByRole('button', { name: '移除' }).click()
  await expect(page.getByText('已將 Carol 移出群組')).toBeVisible()
  await page.getByRole('button', { name: '刪除群組' }).click()
  await page.getByRole('dialog', { name: '刪除群組' }).getByRole('button', { name: '刪除群組' }).click()
  await expect(page).toHaveURL(/\/$/)
  await expect(page.getByRole('list', { name: '群組' }).getByText('露營')).toHaveCount(0)
})
