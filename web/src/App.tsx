/** Vesica's root: a two-route app (case list, case workspace) over the
 * hash, so the embedded SPA needs no router dependency and every deep link
 * survives a full page reload through the SPA fallback. */

import { useCallback, useEffect, useState } from 'react';
import { CaseListView } from './CaseListView';
import { WorkspaceView } from './WorkspaceView';

function routeFromHash(): string | null {
  const match = window.location.hash.match(/^#\/case\/([A-Za-z0-9]+)$/);
  return match ? match[1] : null;
}

export default function App() {
  const [caseId, setCaseId] = useState<string | null>(routeFromHash);

  useEffect(() => {
    const onHashChange = () => setCaseId(routeFromHash());
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, []);

  const open = useCallback((id: string) => {
    window.location.hash = `#/case/${id}`;
  }, []);

  const back = useCallback(() => {
    window.location.hash = '';
  }, []);

  return (
    <div className="app-shell">
      <a className="skip-link" href="#main">Skip to content</a>
      <div id="main" style={{ display: 'contents' }}>
        {caseId ? (
          <WorkspaceView caseId={caseId} onBack={back} />
        ) : (
          <CaseListView onOpen={open} />
        )}
      </div>
    </div>
  );
}
