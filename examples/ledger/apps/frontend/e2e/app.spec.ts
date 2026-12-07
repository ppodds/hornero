import { PASSWORD, expect, register, rows, test } from './fixtures'

test('signs a newcomer up, with a ledger of their own', async ({ page, tag }) => {
  await page.goto('/')
  await expect(page).toHaveURL(/\/login$/)
  await page.getByRole('link', { name: '註冊' }).click()
  // The login page has a username field too: wait for the other page.
  await expect(page.getByRole('heading', { name: '建立帳號' })).toBeVisible()

  await page.getByLabel('使用者名稱').fill(`New_${tag}`)
  await page.getByLabel('顯示名稱').fill('新朋友')
  await page.getByLabel('密碼').fill('short')
  await page.getByRole('button', { name: '註冊' }).click()
  await expect(page.getByText('密碼至少 8 個字元')).toBeVisible()

  await page.getByLabel('密碼').fill(PASSWORD)
  await page.getByRole('button', { name: '註冊' }).click()
  await expect(page.getByRole('heading', { name: '我的群組' })).toBeVisible()
  // Every account starts with a personal ledger, owned by them.
  const personal = page.getByRole('list', { name: '群組' }).getByRole('link')
  await expect(personal).toHaveCount(1)
  await expect(personal).toContainText('我的帳本')
  await expect(personal).toContainText('擁有者')
  await expect(page.getByText(`@new_${tag}`)).toBeVisible()
})

test('logs in and out, and back where the visitor was going', async ({ page, playwright, baseURL, tag }) => {
  // Registered elsewhere: the page has no session.
  const elsewhere = await playwright.request.newContext({ baseURL })
  const bob = await register(elsewhere, `bob_${tag}`, 'Bob')
  await elsewhere.dispose()

  await page.goto(`/groups/${bob.personal}/settle`)
  await expect(page).toHaveURL(/\/login\?redirect=/)
  await page.getByLabel('使用者名稱').fill(`bob_${tag}`)
  await page.getByLabel('密碼').fill('wrong password')
  await page.getByRole('button', { name: '登入' }).click()
  await expect(page.getByRole('alert')).toHaveText('使用者名稱或密碼錯誤')

  await page.getByLabel('密碼').fill(PASSWORD)
  await page.getByRole('button', { name: '登入' }).click()
  await expect(page).toHaveURL(new RegExp(`/groups/${bob.personal}/settle$`))
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('結算')

  await page.getByRole('button', { name: '登出' }).click()
  await expect(page).toHaveURL(/\/login$/)
  await page.goto('/')
  await expect(page).toHaveURL(/\/login$/)
})

test('shows a group someone is not in as missing', async ({ page, me, someone }) => {
  const { person: bob } = await someone('Bob')
  await page.goto(`/groups/${bob.personal}`)
  await expect(page.getByRole('heading', { name: '找不到這個群組' })).toBeVisible()
  // The same for a group that never existed.
  await page.goto('/groups/999999')
  await expect(page.getByRole('heading', { name: '找不到這個群組' })).toBeVisible()
  expect(me.personal).not.toBe(bob.personal)
})

test('navigates between the pages of a group', async ({ page, me }) => {
  await page.goto(`/groups/${me.personal}`)
  const nav = page.getByRole('navigation', { name: '主要導覽' })
  for (const [name, path, heading] of [
    ['收支紀錄', '/transactions', '收支紀錄'],
    ['結算', '/settle', '結算'],
    ['成員', '/members', '成員'],
    ['分類', '/categories', '分類管理'],
    ['總覽', '', '我的帳本'],
  ] as const) {
    await nav.getByRole('link', { name }).click()
    await expect(page).toHaveURL(new RegExp(`/groups/${me.personal}${path}$`))
    await expect(page.getByRole('heading', { level: 1 })).toHaveText(heading)
    await expect(nav.getByRole('link', { name })).toHaveAttribute('aria-current', 'page')
  }
})

test('switches groups, staying on the same page', async ({ page, me }) => {
  const trip = await me.createGroup('東京五日遊')
  await page.goto(`/groups/${me.personal}/settle`)
  await page.getByLabel('目前的群組').selectOption({ label: '東京五日遊' })
  await expect(page).toHaveURL(new RegExp(`/groups/${trip}/settle$`))
  await page.getByLabel('目前的群組').selectOption({ label: '所有群組' })
  await expect(page).toHaveURL(/\/$/)
})

test('serves the API documentation through the proxy', async ({ page, request, me }) => {
  const document = await (await request.get('/api/docs/openapi.json')).json()
  expect(document.info.title).toBe('Ledger API')
  expect(Object.keys(document.paths)).toContain('/api/groups/{group_id}/settlements')

  await page.goto(`/groups/${me.personal}`)
  const [docs] = await Promise.all([
    page.waitForEvent('popup'),
    page.getByRole('link', { name: /API 文件/ }).click(),
  ])
  await expect(docs.getByRole('heading', { name: /Ledger API/ })).toBeVisible()
})

for (const path of ['', '/transactions', '/settle', '/members', '/categories']) {
  test(`fits the group page ${path || '/'} on a phone`, { tag: '@mobile' }, async ({ page, me }) => {
    await page.goto(`/groups/${me.personal}${path}`)
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
    await page.waitForLoadState('networkidle')
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    )
    expect(overflow).toBe(0)
  })
}

test('records a transaction on a phone', { tag: '@mobile' }, async ({ page, me, tag }) => {
  await page.goto(`/groups/${me.personal}/transactions`)
  await page.getByRole('button', { name: '新增紀錄' }).tap()
  const form = page.getByRole('dialog', { name: '新增紀錄' })
  await form.getByLabel('金額').fill('65')
  await form.getByRole('button', { name: '餐飲' }).tap()
  await form.getByLabel(/備註/).fill(tag)
  await form.getByRole('button', { name: '儲存' }).tap()
  await expect(rows(page, tag)).toContainText('−$65')
})

test('fits the split editor on a phone', { tag: '@mobile' }, async ({ page, me, someone }) => {
  const { person: bob } = await someone('Bob')
  const { person: carol } = await someone('Carol')
  const group = await me.groupWith('東京五日遊', bob, carol)
  await page.goto(`/groups/${group}/transactions`)
  await page.getByRole('button', { name: '新增紀錄' }).tap()
  const form = page.getByRole('dialog', { name: '新增紀錄' })
  await form.getByLabel('金額').fill('1000')
  for (const method of ['指定金額', '依比例']) {
    await form.getByRole('radio', { name: method }).tap()
    const overflow = await form.evaluate((dialog) =>
      [dialog, ...dialog.querySelectorAll('*')].some((element) => element.scrollWidth > element.clientWidth + 1 && getComputedStyle(element).overflowX !== 'visible'),
    )
    expect(overflow, method).toBe(false)
  }
})
