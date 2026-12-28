import { Route, Routes } from 'react-router';
import { Layout } from './components/layout';
import { BlockPage } from './pages/block';
import { FindingPage } from './pages/finding';
import { FindingsPage } from './pages/findings';
import { HistoryPage } from './pages/history';
import { JoinedPage } from './pages/joined';
import { JoinedItemPage } from './pages/joined-item';
import { NotFoundPage } from './pages/not-found';
import { NotesPage } from './pages/notes';
import { SearchPage } from './pages/search';
import { SettingsPage } from './pages/settings';
import { WhatsNewPage } from './pages/whats-new';

export function App() {
  return (
    <Routes>
      <Route element={<Layout />}>
        <Route index element={<FindingsPage key="discoveries" view="discoveries" />} />
        <Route path="inscriptions" element={<FindingsPage key="inscriptions" view="inscriptions" />} />
        <Route path="stamps" element={<FindingsPage key="stamps" view="stamps" />} />
        <Route path="joined" element={<JoinedPage />} />
        <Route path="joined/:hash" element={<JoinedItemPage />} />
        <Route path="finding/:id" element={<FindingPage />} />
        <Route path="block/:id" element={<BlockPage />} />
        <Route path="search" element={<SearchPage />} />
        <Route path="new" element={<WhatsNewPage />} />
        <Route path="notes" element={<NotesPage />} />
        <Route path="history" element={<HistoryPage />} />
        <Route path="settings" element={<SettingsPage />} />
        <Route path="*" element={<NotFoundPage />} />
      </Route>
    </Routes>
  );
}
