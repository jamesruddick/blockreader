import type { Entry } from './types';

export class ApiError extends Error {
  readonly code: string;
  readonly current: Entry | null;

  constructor(message: string, code: string, current: Entry | null = null) {
    super(message);
    this.code = code;
    this.current = current;
  }
}

type Query = Record<string, string | number | boolean | null | undefined>;

export function url(path: string, query: Query = {}): string {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value !== null && value !== undefined && value !== '' && value !== false) params.set(key, String(value));
  }
  const text = params.toString();
  return `/api${path}${text && `?${text}`}`;
}

async function request<T>(address: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(address, init);
  } catch (error) {
    if (init?.signal?.aborted) throw error;
    throw new ApiError('BlockReader is not answering. Check that it is still running, then try again.', 'offline');
  }
  const body = await response.json().catch(() => null);
  if (response.ok && body !== null) return body as T;
  const error = body?.error;
  throw new ApiError(error?.message ?? 'Something went wrong. Try again.', error?.code ?? 'unknown', error?.current ?? null);
}

export const get = <T>(address: string, signal?: AbortSignal) => request<T>(address, { signal });

export const send = <T>(method: 'POST' | 'PUT' | 'PATCH' | 'DELETE', path: string, body: unknown = {}) =>
  request<T>(url(path), { method, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });

export const messageOf = (error: unknown) => (error instanceof Error ? error.message : 'Something went wrong. Try again.');
