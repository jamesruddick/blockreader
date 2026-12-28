import { send } from './client';
import type { Entry, Place, Verdict } from './types';

export const setBookmark = (place: Place, bookmarked: boolean) => send<Entry>('POST', '/notes', { place, bookmarked });
export const addNote = (place: Place, body: string) => send<Entry>('POST', '/notes', { place, body });
export const changeEntry = (entry: Entry, change: { body?: string; bookmarked?: boolean }) =>
  send<Entry>('PATCH', `/notes/${entry.id}`, { version: entry.version, ...change });
export const deleteEntry = (entry: Entry) => send<Entry>('DELETE', `/notes/${entry.id}`, { version: entry.version });
export const correct = (finding: number, verdict: Verdict | null) => send<Entry>('PUT', '/corrections', { finding, verdict });
export const undo = (id: number) => send<Entry>('POST', `/history/${id}/undo`);
