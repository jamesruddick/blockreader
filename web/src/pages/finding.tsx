import { Link, useParams } from 'react-router';
import { cache } from '@/api/cache';
import type { FindingDetail } from '@/api/types';
import { useData } from '@/api/use-data';
import { LevelBadge } from '@/components/badge';
import { buttonClass } from '@/components/button';
import { Content, DownloadLink } from '@/components/content';
import { CopyButton } from '@/components/copy-button';
import { Correction } from '@/components/correction';
import { Disclosure } from '@/components/disclosure';
import { EntryTools } from '@/components/entry-tools';
import { JoinedRow } from '@/components/finding-row';
import { HexView } from '@/components/hex-view';
import { Facts, PageTitle, Section } from '@/components/page';
import { PreviewNotice } from '@/components/picture';
import { ErrorNote, Loading } from '@/components/state';
import { count, fieldName, fileType, moment, size, sourceName, viewName } from '@/lib/format';
import { marksIn } from '@/lib/hex';

const MAX_FIELDS = 20;

export function FindingPage() {
  const { id = '' } = useParams();
  const { data: f, error, reload, change } = useData<FindingDetail>(`/api/findings/${id}`);
  if (!f) {
    return (
      <>
        <PageTitle title="Finding" />
        {error ? <ErrorNote message={error} onRetry={reload} /> : <Loading />}
      </>
    );
  }
  const fields = [...new Set(f.spans.map(s => s.field))];
  // Lists hold copies of this finding, which are out of date after a change.
  const update = (work: () => void) => {
    cache.clear();
    work();
  };
  return (
    <>
      <PageTitle title={`Finding in Block ${count(f.height)}`} />
      <div className="mb-6 flex flex-wrap items-center gap-3">
        <LevelBadge level={f.level} />
        <p className="text-sm">
          {f.corrected && 'Set by hand. '}
          {f.reason}
        </p>
      </div>
      {f.picture && <PreviewNotice />}
      <Content id={f.id} item={f} wide={f.reason.includes('drawing')} />
      <div className="mt-6 flex flex-col gap-6">
        <EntryTools
          place={{ finding: f.id }}
          entry={f.note}
          onChange={note => {
            change(d => ({ ...d, note }));
          }}>
          <DownloadLink id={f.id} />
          <Link to={`/block/${f.height}?tx=${f.tx}`} className={buttonClass()}>
            Open in Block
          </Link>
        </EntryTools>
        <Correction finding={f} onChange={() => update(reload)} />
      </div>
      {f.joined && (
        <Section title="Part of a Joined Item">
          <ul className="border-t border-line">
            <JoinedRow item={f.joined} />
          </ul>
        </Section>
      )}
      <Section title="Details">
        <Facts
          items={[
            ['List', viewName[f.view]],
            ['Type', fileType(f.mime, f.kind)],
            ['Size', size(f.len)],
            ['Stored In', sourceName(f.source)],
            ['Block Time', f.time === null ? 'Unknown' : moment(f.time)],
            [
              'Transaction ID',
              <span key="txid" className="flex items-center gap-1">
                <span className="font-mono text-xs break-all">{f.txid}</span>
                <CopyButton text={f.txid} label="Copy Transaction ID" compact />
              </span>,
            ],
            ...(f.link
              ? ([
                  [
                    'Shows Content Of',
                    <Link key="link" to={`/search?q=${f.link}`} className="font-mono text-xs break-all">
                      {f.link}
                    </Link>,
                  ],
                ] as [string, React.ReactNode][])
              : []),
          ]}
        />
      </Section>
      {fields.length > 0 && (
        <Section title="Stored Bytes">
          <div className="border-t border-line">
            {fields.slice(0, MAX_FIELDS).map(field => (
              <Disclosure key={field} title={<span className="font-medium">{fieldName(field)}</span>} startOpen={fields.length === 1}>
                {() => <HexView block={f.blockHash} tx={f.tx} field={field} marks={marksIn(f.spans, field)} />}
              </Disclosure>
            ))}
          </div>
          {fields.length > MAX_FIELDS && <p className="mt-3 text-sm text-faint">Open the block to see the other {count(fields.length - MAX_FIELDS)} fields.</p>}
        </Section>
      )}
    </>
  );
}
