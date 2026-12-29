import type { APIRequestContext } from '@playwright/test';

export async function scanned(request: APIRequestContext) {
  for (let i = 0; i < 120; i++) {
    const status = await (await request.get('/api/status')).json();
    if (status.stage === 'up-to-date') return status;
    await new Promise(done => setTimeout(done, 500));
  }
  throw new Error('The demo chain was not scanned in time');
}

/** The first finding in a block. */
export async function findingIn(request: APIRequestContext, height: number, view = 'discoveries') {
  const query = `view=${view}&level=clear,possible,repeated,raw&from=${height}&to=${height}`;
  const page = await (await request.get(`/api/findings?${query}`)).json();
  return page.items[0];
}
