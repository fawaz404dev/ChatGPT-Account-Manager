import { mkdir } from 'node:fs/promises'
import { expect, test, type Page } from '@playwright/test'
import { en, ar } from '../src/copy'
import { app, avatarEndpoint } from './fixtures/manager-preview'

const destination = 'docs/screenshots'
const demoNames = {
  en: ['Personal', 'Design Studio', 'Engineering', 'Research'],
  ar: ['شخصي', 'استوديو التصميم', 'الهندسة', 'الأبحاث'],
}

async function capture(page: Page, name: string) {
  await mkdir(destination, { recursive: true })
  await page.evaluate(() => document.fonts.ready.then(() => true))
  await page.screenshot({
    path: destination + '/' + name + '.png',
    animations: 'disabled',
    caret: 'hide',
  })
}

for (const language of ['en', 'ar'] as const) {
  const text = language === 'en' ? en : ar
  const names = demoNames[language]
  for (const theme of ['light', 'dark'] as const) {
    const suffix = language + '-' + theme
    test('dashboard and workflows in ' + suffix, async ({page}) => {
      await page.setViewportSize({width: 1100, height: 1120})
      await page.route(avatarEndpoint, route => route.abort())
      await app(page, names.length, null, language, 'main', true, { names, theme })
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme)
      await expect(page.locator('html')).toHaveAttribute('dir', language === 'ar' ? 'rtl' : 'ltr')
      await expect(page.locator('.add-card')).toBeInViewport()
      await capture(page, 'dashboard-' + suffix)
      await page.setViewportSize({width: 1060, height: 900})

      const dialog = page.getByRole('dialog')
      const dismiss = async () => {
        await dialog.getByRole('button', {name: text.dismiss, exact: true}).click()
        await expect(dialog).toBeHidden()
      }
      const options = page.getByRole('button', {name: text.options(names[0]), exact: true})
      const openOption = async (name: string) => {
        await options.click()
        await page.getByRole('menuitem', {name, exact: true}).click()
        await expect(dialog).toBeVisible()
      }
      const settings = page.getByRole('button', {name: text.settings, exact: true})
      await settings.click()
      await expect(dialog.getByRole('switch').first()).toBeVisible()
      await capture(page, 'settings-' + suffix)
      await dismiss()

      await page.getByRole('button', {name: text.addAccount, exact: true}).click()
      await dialog.getByLabel(text.displayName).fill(language === 'en' ? 'Side Project' : 'مشروع جانبي')
      await capture(page, 'add-account-' + suffix)
      await dismiss()

      await options.click()
      await expect(page.getByRole('menu')).toBeVisible()
      await capture(page, 'account-menu-' + suffix)
      await page.keyboard.press('Escape')
      await expect(page.getByRole('menu')).toBeHidden()

      if (theme === (language === 'en' ? 'light' : 'dark')) {
        await openOption(text.edit)
        await capture(page, 'edit-account-' + suffix)
        await dismiss()

        await openOption(text.library)
        await capture(page, 'link-history-' + suffix)
        await dismiss()

        await openOption(text.remove)
        await capture(page, 'remove-account-' + suffix)
        await dialog.getByRole('button', {name: text.removeManager, exact: false}).click()
        await expect(dialog).toBeHidden()
        await settings.click()
        await dialog.getByRole('button', {name: new RegExp(text.removed)}).click()
        await expect(dialog.getByRole('button', {name: text.restore, exact: true})).toBeVisible()
        await capture(page, 'removed-accounts-' + suffix)
        await dialog.getByRole('button', {name: text.restore, exact: true}).click()
        await expect(dialog).toBeHidden()

        await page.getByRole('button', {name: text.about, exact: true}).click()
        await expect(dialog).toBeVisible()
        await capture(page, 'about-' + suffix)
        await dismiss()

        await page.getByRole('button', {name: text.developer.credit, exact: true}).click()
        await expect(dialog.getByRole('heading', {name: text.developer.company})).toBeVisible()
        await capture(page, 'developer-' + suffix)
        await dismiss()

        await page.keyboard.press('Control+f')
        await page.getByRole('searchbox').fill(names[0])
        await expect(page.locator('article')).toHaveCount(1)
        await capture(page, 'search-' + suffix)
        await page.getByRole('searchbox').fill('')
        await page.keyboard.press('Escape')
      }

      await page.locator('.open-account').filter({hasText: names[2]}).click()
      await page.evaluate('window.switchPhase("importing")')
      await expect(page.locator('.switch-activity')).toContainText(text.phases.importing)
      await capture(page, 'switching-' + suffix)
      if (theme === (language === 'en' ? 'light' : 'dark')) {
        await page.evaluate('window.finishSwitch()')
        await page.getByRole('button', {name: text.confirmSignIn, exact: true}).click()
        await expect(dialog).toBeVisible()
        await capture(page, 'confirm-sign-in-' + suffix)
      }
    })
  }

  test('welcome, compatibility and tray in ' + language, async ({browser}) => {
    const theme = language === 'en' ? 'light' : 'dark'
    const suffix = language + '-' + theme
    for (const state of ['welcome', 'compatibility', 'tray'] as const) {
      const page = await browser.newPage({viewport: state === 'tray'
        ? {width: 310, height: 350} : {width: 880, height: 640}})
      try {
        await page.route(avatarEndpoint, route => route.abort())
        await app(page, state === 'tray' ? names.length : 0,
          state === 'compatibility' ? 'unsupported' : null, language,
          state === 'tray' ? 'tray-menu' : 'main', false, {names, theme})
        await capture(page, state + '-' + suffix)
      } finally {
        await page.close()
      }
    }
  })
}
