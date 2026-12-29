import { copyFileSync } from 'node:fs';
import path from 'node:path';
import { expect, type Page, test } from '@playwright/test';
import { answerPreviews, findingIn, PREVIEWS, scanned } from './helpers';

test.beforeEach(async ({ page, request }) => {
  await scanned(request);
  await answerPreviews(page);
});

const rows = (page: Page) => page.getByRole('main').getByRole('article');

test('filters narrow the list, stay in the address, and can be cleared', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('The Times 03/Jan/2009')).toBeVisible();
  await page.getByRole('searchbox').fill('harbor');
  await page.getByRole('button', { name: 'Apply' }).click();
  await expect(rows(page)).toHaveCount(1);
  await expect(page).toHaveURL(/q=harbor/);
  await page.reload();
  await expect(page.getByRole('searchbox')).toHaveValue('harbor');
  await page.getByRole('button', { name: 'Clear', exact: true }).last().click();
  await expect(page.getByText('The Times 03/Jan/2009')).toBeVisible();
  await page.getByRole('combobox', { name: 'Type' }).click();
  await page.getByRole('option', { name: 'Image' }).click();
  await expect(page).toHaveURL(/kind=image/);
  await expect(rows(page).first()).toContainText('Image');
  await page.getByRole('button', { name: 'Possible' }).click();
  await expect(page).toHaveURL(/level=clear%2Cpossible/);
  await expect(rows(page).filter({ hasText: 'Possible' }).first()).toBeVisible();
});

test('dropdowns work by keyboard', async ({ page }) => {
  await page.goto('/');
  const order = page.getByRole('combobox', { name: 'Order' });
  await order.focus();
  await page.keyboard.press('ArrowDown');
  await expect(order).toHaveAttribute('aria-expanded', 'true');
  await page.keyboard.press('Escape');
  await expect(order).toHaveAttribute('aria-expanded', 'false');
  await expect(page).not.toHaveURL(/order=/);
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/order=newest/);
  await expect(order).toHaveText('Newest First');
  await expect(order).toBeFocused();
});

test('the strip jumps by pointer and by keyboard', async ({ page }) => {
  await page.goto('/');
  const strip = page.getByRole('slider');
  const box = (await strip.boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.55, box.y + box.height / 2);
  await expect(page).toHaveURL(/from=1000/);
  await expect(rows(page).first()).not.toContainText('The Times');
  await strip.focus();
  await page.keyboard.press('Home');
  await expect(page).toHaveURL(/from=0/);
  await expect(rows(page).first()).toContainText('The Times');
});

test('going back returns to the same place', async ({ page }) => {
  await page.goto('/inscriptions');
  const row = page.getByRole('link', { name: /Image/ }).nth(12);
  await row.scrollIntoViewIfNeeded();
  const before = await page.evaluate(() => window.scrollY);
  expect(before).toBeGreaterThan(300);
  await row.click();
  await expect(page.getByRole('heading', { name: /Finding in Block/ })).toBeVisible();
  expect(await page.evaluate(() => window.scrollY)).toBe(0);
  await page.goBack();
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(before - 60);
});

test('chain text is only ever text', async ({ page, request }) => {
  let alerted = false;
  page.on('dialog', () => {
    alerted = true;
  });
  await page.goto('/?from=505&to=505');
  await expect(page.getByText("<script>alert('harmless text')</script>")).toBeVisible();
  await page.goto('/?from=322&to=322');
  await expect(rows(page)).toHaveCount(1);
  expect(await page.locator('a[href^="http"]').count()).toBe(0);
  const hidden = await findingIn(request, 801);
  await page.goto(`/finding/${hidden.id}`);
  await expect(page.getByLabel('Text', { exact: true })).toContainText('U+202E');
  expect(await page.getByLabel('Text', { exact: true }).textContent()).not.toMatch(/[\u200b\u202e]/);
  expect(alerted).toBe(false);
});

test('whole images can be shown without a tap', async ({ page, request }) => {
  const image = await findingIn(request, 400);
  await page.goto('/settings');
  await page.getByRole('button', { name: 'Show Images' }).click();
  await expect(page.getByRole('button', { name: 'Show Images' })).toHaveAttribute('aria-pressed', 'true');
  expect(await page.evaluate(key => localStorage.getItem(key), PREVIEWS)).toBe('images');
  // The first-use answer is set again on each load, so the choice is carried over the same way.
  await answerPreviews(page, 'images');
  await page.goto(`/finding/${image.id}`);
  const button = page.getByRole('button', { name: 'Hide Image From Block 400' });
  await expect(button.locator('img')).toHaveAttribute('src', /\/api\/images\/\w+$/);
  await button.click();
  await expect(page.getByRole('button', { name: 'Show Image From Block 400' }).locator('img')).toHaveAttribute('src', /preview$/);
});

test('a full image is requested only after a tap', async ({ page, request }) => {
  const image = await findingIn(request, 400);
  const full: string[] = [];
  page.on('request', r => /\/api\/images\/\w+$/.test(r.url()) && full.push(r.url()));
  await page.goto(`/finding/${image.id}`);
  const button = page.getByRole('button', { name: 'Show Image From Block 400' });
  await expect(button.locator('img')).toHaveAttribute('src', /preview$/);
  expect(full).toEqual([]);
  await button.click();
  await expect(page.getByRole('button', { name: 'Hide Image From Block 400' })).toBeVisible();
  await expect.poll(() => full.length).toBe(1);
  await expect
    .poll(() =>
      page
        .locator('main img')
        .first()
        .evaluate((i: HTMLImageElement) => i.naturalWidth),
    )
    .toBe(64);
});

test('bookmarks, notes, corrections, and undo', async ({ page, request }) => {
  const finding = await findingIn(request, 140);
  await page.goto(`/finding/${finding.id}`);
  await page.getByRole('button', { name: 'Bookmark' }).click();
  await expect(page.getByRole('button', { name: 'Bookmark' })).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Add Note' }).click();
  await page.getByLabel('Note', { exact: true }).fill('A dedication\n<b>not bold</b>');
  await page.getByRole('button', { name: 'Save Note' }).click();
  await expect(page.getByText('<b>not bold</b>')).toBeVisible();
  await page.getByRole('button', { name: 'Not a Message' }).click();
  await expect(page.getByText('Set by hand.')).toBeVisible();
  await expect(page.getByText('The automatic level is Clear.')).toBeVisible();

  await page.getByRole('link', { name: 'Notes', exact: true }).first().click();
  await expect(page.getByText('A dedication')).toBeVisible();
  await page.getByRole('button', { name: /^Delete/ }).click();
  await expect(page.getByText('Nothing Here Yet')).toBeVisible();

  await page.getByRole('link', { name: 'History' }).first().click();
  await expect(page.getByText('Deleted', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: /^Undo, Deleted/ }).click();
  await expect(page.getByText('Undid: Deleted')).toBeVisible();
  await page.goto('/notes');
  await expect(page.getByText('A dedication')).toBeVisible();
  await expect(page.getByText('Not a Message')).toBeVisible();
  const again = await findingIn(request, 140);
  expect(again.corrected).toBe(true);
  expect(again.level).not.toBe('clear');
});

test('two people editing one note lose nothing', async ({ page, request, context }) => {
  const finding = await findingIn(request, 141);
  const other = await context.newPage();
  for (const p of [page, other]) {
    await p.goto(`/finding/${finding.id}`);
    await p.getByRole('button', { name: 'Add Note' }).click();
  }
  await other.getByLabel('Note', { exact: true }).fill('Written first');
  await other.getByRole('button', { name: 'Save Note' }).click();
  await expect(other.getByText('Written first')).toBeVisible();
  await page.getByLabel('Note', { exact: true }).fill('Written second');
  await page.getByRole('button', { name: 'Save Note' }).click();
  await expect(page.getByText('Someone else changed this note first')).toBeVisible();
  await expect(page.getByText('Written first')).toBeVisible();
  await expect(page.getByLabel('Note', { exact: true })).toHaveValue('Written second');
  await page.getByRole('button', { name: 'Replace It With Mine' }).click();
  await expect(page.getByText('Written second')).toBeVisible();
  await page.goto('/history');
  await expect(page.getByText('Written first').first()).toBeVisible();
});

test('a block shows its fields with the found bytes marked', async ({ page }) => {
  await page.goto('/block/12');
  await page.getByRole('button', { name: /^Transaction 1/ }).click();
  await page.getByRole('button', { name: /Output 1 Script.*Part of a Finding/ }).click();
  const text = page.getByRole('region', { name: 'Text From Byte 0' });
  await expect(text.locator('mark')).toContainText('Hello to whoev');
  await page.goto('/block/230');
  await page.getByRole('link', { name: 'Next With Findings' }).click();
  await expect(page.getByRole('heading', { name: 'Block 322' })).toBeVisible();
  await page.getByRole('link', { name: 'Previous', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Block 321' })).toBeVisible();
});

test('large fields load in parts', async ({ page }) => {
  await page.goto('/block/1401?tx=1');
  await page.getByRole('button', { name: /Output 1 Script/ }).click();
  await expect(page.getByRole('region', { name: 'Hex From Byte 0' })).toBeVisible();
  await page.getByRole('button', { name: /Load More \(4\.1 KB of 20 KB\)/ }).click();
  await expect(page.getByRole('region', { name: 'Hex From Byte 4,096' })).toBeVisible();
});

test('a joined image lists its pieces and downloads byte for byte', async ({ page, request }) => {
  await page.goto('/joined');
  await page
    .getByRole('article')
    .filter({ hasText: 'Transactions That Spend From One Another' })
    .filter({ hasText: 'Verified' })
    .getByRole('link')
    .first()
    .click();
  await expect(page.getByRole('list').getByRole('link', { name: /^Block 9/ })).toHaveCount(3);
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('link', { name: 'Download' }).click()]);
  expect(file.suggestedFilename()).toMatch(/^joined-\w+\.jpg$/);
  const hash = page.url().split('/').at(-1)!;
  const body = await (await request.get(`/api/files/${hash}`)).body();
  const digest = await crypto.subtle.digest('SHA-256', new Uint8Array(body));
  expect(Buffer.from(digest).toString('hex')).toBe(hash);
});

test('missing pieces can be searched for', async ({ page }) => {
  await page.goto('/joined');
  await page.getByRole('article').filter({ hasText: 'List of Transactions' }).getByRole('link').first().click();
  await expect(page.getByText('1 piece missing')).toBeVisible();
  await page.getByRole('button', { name: 'Search for Missing Pieces' }).click();
  await expect(page.getByText('The search is done. 0 pieces found.')).toBeVisible({ timeout: 20_000 });
});

test('search finds blocks, transactions, and words', async ({ page, request }) => {
  await page.goto('/search');
  const box = page.getByLabel('Search For');
  await box.fill('1,210');
  await box.press('Enter');
  await expect(page.getByRole('link', { name: 'Open Block 1,210' })).toBeVisible();
  const finding = await findingIn(request, 12);
  await box.fill(finding.txid);
  await box.press('Enter');
  await page.getByRole('link', { name: 'Open Transaction in Block 12' }).click();
  await expect(page.getByRole('heading', { name: 'Selected Transaction' })).toBeVisible();
  await page.goto('/search?q=rivers');
  await expect(page.getByText('the long patience of rivers')).toBeVisible();
});

test('lists export with the filters in use', async ({ page, request }) => {
  await page.goto('/?q=harbor');
  const href = await page.getByRole('link', { name: 'CSV' }).getAttribute('href');
  const csv = await (await request.get(href!)).text();
  expect(csv.trim().split('\n').length).toBe(2);
  expect(csv).toContain('harbor lights');
});

test('copying works on a plain http address', async ({ page, request }) => {
  const finding = await findingIn(request, 12);
  await page.addInitScript(() => {
    Object.defineProperty(window, 'isSecureContext', { value: false });
    document.addEventListener('copy', () => {
      const area = document.activeElement as HTMLTextAreaElement;
      (window as unknown as { copied: string }).copied = area.value;
    });
  });
  await page.goto(`/finding/${finding.id}`);
  await page.getByRole('button', { name: 'Copy Text' }).click();
  await expect(page.getByText('Copied', { exact: true })).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { copied: string }).copied)).toBe('Hello to whoever finds this in the far future');
  await expect(page.getByRole('button', { name: 'Copy Text' })).toBeFocused();
});

test('the storage question offers all four answers', async ({ page }) => {
  const sent: unknown[] = [];
  await page.route('**/api/status', async route => {
    const response = await route.fetch();
    await route.fulfill({ json: { ...(await response.json()), stage: 'limit-reached', height: 1500 } });
  });
  await page.route('**/api/storage/decision', route => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ json: { ok: true } });
  });
  await page.goto('/notes');
  const panel = page.getByRole('region', { name: 'The Storage Limit Is Reached' });
  await panel.getByLabel('New Limit in GB').fill('250');
  for (const name of ['Raise the Limit', 'Remove Routine Token Previews', 'Remove All Ordinals and Stamps Previews', 'Stop Here and Keep the Results']) {
    await panel.getByRole('button', { name }).click();
    await expect(panel.getByRole('button', { name })).toBeEnabled();
  }
  expect(sent).toEqual([{ choice: 'raise', limitGb: 250 }, { choice: 'drop-routine' }, { choice: 'drop-previews' }, { choice: 'stop' }]);
});

test('everything can be reached by keyboard', async ({ page }) => {
  await page.goto('/');
  await expect(rows(page).first()).toBeVisible();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('link', { name: 'Skip to Content' })).toBeFocused();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Tab');
  await expect(page.getByRole('link', { name: 'CSV' })).toBeFocused();
  await page.setViewportSize({ width: 375, height: 800 });
  await page.getByRole('button', { name: 'Menu' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Menu' })).toBeFocused();
  await page.keyboard.press('Enter');
  await page.getByRole('dialog').getByRole('link', { name: 'Stamps' }).press('Enter');
  await expect(page.getByRole('heading', { name: 'Stamps' })).toBeVisible();
});

test('new blocks appear on their own, with a badge', async ({ page }) => {
  await page.goto('/new');
  await expect(page.getByText('No New Findings Yet')).toBeVisible();
  await page.goto('/');
  await expect(page.getByText('The Times 03/Jan/2009')).toBeVisible();
  const blocks = path.resolve(import.meta.dirname, '../../target/e2e/blocks');
  copyFileSync(path.join(blocks, 'later/blk00002.dat'), path.join(blocks, 'blk00002.dat'));
  await expect(page.getByRole('link', { name: "What's New 1 new" })).toBeVisible({ timeout: 40_000 });
  await expect(page.getByText('Fresh news from the newest block')).toBeVisible();
  await page.getByRole('link', { name: /What's New/ }).click();
  await expect(page.getByText('Fresh news from the newest block')).toBeVisible();
  await expect(page.getByRole('link', { name: "What's New", exact: true })).toBeVisible();
  await page.reload();
  await expect(page.getByText('Nothing New Since Your Last Visit')).toBeVisible();
  await page.getByRole('button', { name: 'Everything New' }).click();
  await expect(page.getByText('Fresh news from the newest block')).toBeVisible();
});

test('a new scan keeps the notes', async ({ page, request }) => {
  await page.goto('/settings');
  await page.getByRole('button', { name: 'Scan Everything Again' }).click();
  await expect(page.getByText('A New Scan Has Started')).toBeVisible();
  await scanned(request);
  await expect.poll(async () => (await findingIn(request, 141))?.note?.body, { timeout: 30_000 }).toBe('Written second');
  await expect.poll(async () => (await findingIn(request, 140))?.corrected).toBe(true);
});
