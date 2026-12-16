/** The case list: the product's front door. A bounded table that says when
 * it was cut short, a create form, and the three states every view owes. */

import { useCallback, useEffect, useState } from 'react';
import { ApiProblem, client } from './api';
import type { CaseList } from './types';
import { EmptyState, ErrorState, Loading, PartialBadge } from './ui';

export function CaseListView({ onOpen }: { onOpen: (caseId: string) => void }) {
  const [cases, setCases] = useState<CaseList | null>(null);
  const [error, setError] = useState<Error | null>(null);
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [formError, setFormError] = useState<ApiProblem | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    try {
      setCases(await client.cases('?status=all'));
      setError(null);
    } catch (err) {
      setError(err as Error);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const submit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      setFormError(null);
      setBusy(true);
      try {
        const created = await client.createCase({
          name,
          description: description || undefined,
        });
        setName('');
        setDescription('');
        setCreating(false);
        onOpen(created.id);
      } catch (err) {
        setFormError(err as ApiProblem);
      } finally {
        setBusy(false);
      }
    },
    [name, description, onOpen],
  );

  if (error) return <ErrorState message={error.message} />;
  if (!cases) return <Loading label="Loading cases…" />;

  return (
    <div className="page">
      <div style={{ display: 'flex', alignItems: 'baseline', gap: 16 }}>
        <h1 className="display-lg">Vesica</h1>
        <span className="body-sm muted">Local investigation workspace</span>
        <button
          className="btn btn-primary"
          style={{ marginLeft: 'auto' }}
          onClick={() => setCreating((v) => !v)}
          aria-expanded={creating}
        >
          {creating ? 'Cancel' : 'New case'}
        </button>
      </div>

      {creating && (
        <form className="card" onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <label className="label" htmlFor="case-name">Case name</label>
          <input
            id="case-name"
            className="input"
            value={name}
            onChange={(e) => setName(e.target.value)}
            required
            maxLength={200}
            aria-invalid={formError?.field === 'name'}
            autoFocus
          />
          <label className="label" htmlFor="case-description">What it is for (optional)</label>
          <input
            id="case-description"
            className="input"
            value={description}
            onChange={(e) => setDescription(e.target.value)}
          />
          {formError && (
            <span className="field-error body-sm" role="alert">
              {formError.message}
              {formError.fix && <span className="caption" style={{ display: 'block' }}>{formError.fix}</span>}
            </span>
          )}
          <div>
            <button className="btn btn-primary" type="submit" disabled={busy || name.trim() === ''}>
              {busy ? 'Creating…' : 'Create case'}
            </button>
          </div>
        </form>
      )}

      {cases.cases.length === 0 ? (
        <EmptyState
          title="No cases yet"
          hint="A case is the container one investigation happens inside. Create the first one to begin."
        />
      ) : (
        <div className="panel">
          <table className="table">
            <thead>
              <tr>
                <th scope="col">Case</th>
                <th scope="col">Status</th>
                <th scope="col">Updated</th>
              </tr>
            </thead>
            <tbody>
              {cases.cases.map((c) => (
                <tr key={c.id} tabIndex={0} onClick={() => onOpen(c.id)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') onOpen(c.id);
                    }}>
                  <td>
                    <span className="body-sm" style={{ fontWeight: 600 }}>{c.name}</span>
                    <span className="mono caption" style={{ display: 'block' }}>{c.slug}</span>
                    {c.description && <span className="caption">{c.description}</span>}
                  </td>
                  <td><span className="label">{c.status}</span></td>
                  <td className="caption mono num">{c.updated_at.slice(0, 10)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {cases.truncated && (
            <div style={{ padding: '8px 12px' }}>
              <PartialBadge>{cases.limit} cases shown</PartialBadge>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
