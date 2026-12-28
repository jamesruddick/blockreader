import { expect, test } from '@playwright/test';
import { answerPreviews, findingIn, scanned } from './helpers';

test('the main pages work in Safari on a phone', async ({ page, request }) => {
  await scanned(request);
  await answerPreviews(page);
  const errors: string[] = [];
  page.on('pageerror', e => errors.push(e.message));
  await page.goto('/');
  await expect(page.getByText('The Times 03/Jan/2009')).toBeVisible();
  await page.getByRole('button', { name: 'Filters' }).click();
  await expect(page.getByRole('spinbutton', { name: 'From Block' })).toBeVisible();
  await page.getByRole('button', { name: 'Menu' }).click();
  await page.getByRole('dialog').getByRole('link', { name: 'Inscriptions' }).click();
  await expect(page.getByRole('heading', { name: 'Inscriptions' })).toBeVisible();
  const art = await findingIn(request, 1210);
  await page.goto(`/finding/${art.id}`);
  await expect(page.getByText('the peak').first()).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
  expect(errors).toEqual([]);
});
