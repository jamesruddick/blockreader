import { Link } from 'react-router';
import { buttonClass } from '@/components/button';
import { PageTitle } from '@/components/page';

export function NotFoundPage() {
  return (
    <>
      <PageTitle title="Page Not Found" />
      <p className="mb-5">There is nothing at this address.</p>
      <Link to="/" className={buttonClass('primary')}>
        Go to Discoveries
      </Link>
    </>
  );
}
