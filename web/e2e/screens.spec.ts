import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';
import { findingIn, scanned } from './helpers';

const RULES = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

let paths: string[] = [];

test.beforeAll(async ({ request }) => {
  await scanned(request);
  const [text, art, image] = await Promise.all([findingIn(request, 230), findingIn(request, 1210), findingIn(request, 400)]);
  const joined = (await (await request.get('/api/joined')).json()).items;
  const incomplete = joined.find((j: { method: string }) => j.method === 'list');
  paths = [
    '/',
    '/?level=clear,possible,repeated,raw&order=newest',
    '/?q=nothingmatchesthis',
    '/inscriptions',
    '/stamps',
    '/joined',
    `/joined/${incomplete.hash}`,
    `/finding/${text.id}`,
    `/finding/${art.id}`,
    `/finding/${image.id}`,
    '/block/400?tx=1',
    '/block/0',
    '/search',
    '/search?q=story',
    '/new',
    '/notes',
    '/history',
    '/settings',
    '/no-such-page',
  ];
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`every page fits and is accessible in the ${colorScheme} theme`, async ({ page }) => {
    test.setTimeout(180_000);
    await page.emulateMedia({ colorScheme });
    for (const path of paths) {
      await page.goto(path);
      await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
      await expect(page.getByText('Loading', { exact: true })).toHaveCount(0);
      const wider = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      expect(wider, `${path} scrolls sideways`).toBeLessThanOrEqual(0);
      const { violations } = await new AxeBuilder({ page }).withTags(RULES).analyze();
      expect(
        violations.map(v => `${v.id}: ${v.nodes.map(n => n.target).join(' ')}`),
        path,
      ).toEqual([]);
    }
  });
}

test('controls are large enough to tap', async ({ page }) => {
  for (const path of paths) {
    await page.goto(path);
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    const small = await page.evaluate(() =>
      [...document.querySelectorAll<HTMLElement>('button, select, input, textarea, main a')]
        .filter(e => e.checkVisibility() && !e.closest('.sr-only'))
        // Links inside a sentence are as tall as its lines.
        .filter(e => getComputedStyle(e).display !== 'inline')
        .filter(e => e.getBoundingClientRect().height < 44)
        .map(e => `${e.tagName} ${e.textContent || e.getAttribute('aria-label')}`),
    );
    expect(small, path).toEqual([]);
  }
});

test('images are shown in full without errors', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', m => m.text().includes('Content Security Policy') && errors.push(m.text()));
  const images: string[] = [];
  page.on('request', r => r.url().includes('/api/images/') && images.push(r.url()));
  await page.goto('/inscriptions');
  await expect(page.getByRole('listitem').first()).toBeVisible();
  await expect.poll(() => images.length).toBeGreaterThan(0);
  expect(images.every(u => /\/api\/images\/\w+$/.test(u))).toBe(true);
  expect(errors).toEqual([]);
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`the menu fits and is accessible in the ${colorScheme} theme`, async ({ page, viewport }) => {
    test.skip(viewport!.width >= 1024, 'Wide screens show the sidebar');
    await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
    await page.goto('/notes');
    await page.getByRole('button', { name: 'Menu' }).click();
    const menu = page.getByRole('dialog', { name: 'Menu' });
    await expect(menu).toHaveCSS('opacity', '1');
    await expect(menu.getByRole('link', { name: 'Notes' })).toHaveAttribute('aria-current', 'page');
    expect(await menu.evaluate(m => m.scrollWidth - m.clientWidth)).toBeLessThanOrEqual(0);
    const { violations } = await new AxeBuilder({ page }).withTags(RULES).analyze();
    expect(violations.map(v => v.id)).toEqual([]);
    await menu.getByRole('button', { name: 'Close Menu' }).click();
    await expect(menu).toHaveCount(0);
  });
}
