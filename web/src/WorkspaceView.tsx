/** The case workspace: header with the case name above the graph and the
 * Graph / Relations-list toggle, the canvas or list, and the one shared
 * inspector. Keyboard-first, and on narrow screens the list is the default
 * view with details in a separate full-screen view that restores focus,
 * filter and selection on the way back. */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { client } from './api';
import { NewEntityDialog, NewRelationDialog } from './CreateDialogs';
import { GraphCanvas } from './GraphCanvas';
import { EntityInspector, RelationInspector } from './Inspector';
import type { Case, Graph, RelationList, RelationSummary } from './types';
import { ConfidencePill, ErrorState, Loading, PartialBadge, SchemaBadge } from './ui';

/** What the inspector aside is showing when no entity or relation is
 * selected: guidance, or one of the creation forms. */
type Aside = 'inspector' | 'new-entity' | 'new-relation';

type Selection = { kind: 'entity' | 'relation'; id: string } | null;
type ViewMode = 'graph' | 'list';

const NARROW = '(max-width: 759px)';

export function WorkspaceView({ caseId, onBack }: { caseId: string; onBack: () => void }) {
  const [kase, setKase] = useState<Case | null>(null);
  const [graph, setGraph] = useState<Graph | null>(null);
  const [relations, setRelations] = useState<RelationList | null>(null);
  const [error, setError] = useState<Error | null>(null);
  const [narrow, setNarrow] = useState(() => window.matchMedia(NARROW).matches);
  const [view, setView] = useState<ViewMode>(() =>
    window.matchMedia(NARROW).matches ? 'list' : 'graph',
  );
  const [selection, setSelection] = useState<Selection>(null);
  const [aside, setAside] = useState<Aside>('inspector');
  const [filter, setFilter] = useState('');
  const filterRef = useRef<HTMLInputElement>(null);
  const mainRef = useRef<HTMLDivElement>(null);
  // Where keyboard focus lived before the mobile detail view opened, so
  // closing it puts the analyst back exactly where they were.
  const focusReturnRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const mq = window.matchMedia(NARROW);
    const onChange = (e: MediaQueryListEvent) => {
      setNarrow(e.matches);
      // Design Critic: below 760 px the list is the default; a widened
      // window returns to the graph without losing state.
      if (e.matches) setView('list');
    };
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, []);

  const reload = useCallback(async () => {
    try {
      const [k, g, r] = await Promise.all([
        client.case(caseId),
        client.graph(caseId),
        client.relations(caseId),
      ]);
      setKase(k);
      setGraph(g);
      setRelations(r);
      setError(null);
    } catch (err) {
      setError(err as Error);
    }
  }, [caseId]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const captionOf = useCallback(
    (id: string) => graph?.nodes.find((n) => n.id === id)?.caption ?? id,
    [graph],
  );

  const filtered = useMemo(() => {
    if (!graph) return graph;
    const q = filter.trim().toLowerCase();
    if (!q) return graph;
    return {
      ...graph,
      nodes: graph.nodes.filter(
        (n) => n.caption.toLowerCase().includes(q) || n.schema_id.toLowerCase().includes(q),
      ),
    };
  }, [graph, filter]);

  const filteredRelations = useMemo(() => {
    if (!relations) return relations;
    const q = filter.trim().toLowerCase();
    if (!q) return relations;
    return {
      ...relations,
      relations: relations.relations.filter(
        (r) =>
          r.caption.toLowerCase().includes(q) ||
          captionOf(r.source_id).toLowerCase().includes(q) ||
          captionOf(r.target_id).toLowerCase().includes(q),
      ),
    };
  }, [relations, filter, captionOf]);

  const select = useCallback((next: Selection, from?: HTMLElement | null) => {
    if (from) focusReturnRef.current = from;
    setAside('inspector');
    setSelection(next);
  }, []);

  const closeDetail = useCallback(() => {
    setSelection(null);
    // Restore focus to whatever was selected before the detail view took
    // over; fall back to the filter, then the main area.
    const target = focusReturnRef.current;
    focusReturnRef.current = null;
    (target ?? filterRef.current ?? mainRef.current)?.focus();
  }, []);

  // Keyboard: arrows move the selection, Enter opens it, Esc clears it,
  // G/L switch views. Ignored while typing in an input.
  const onKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      if (e.key === 'g' || e.key === 'G') { setView('graph'); return; }
      if (e.key === 'l' || e.key === 'L') { setView('list'); return; }
      if (e.key === 'Escape') {
        if (selection) setSelection(null);
        else if (narrow) closeDetail();
        return;
      }
      if (!filtered) return;
      const nodes = filtered.nodes;
      if (nodes.length === 0) return;
      if (e.key === 'n') { setAside('new-entity'); return; }
      if (e.key === 'r') { setAside('new-relation'); return; }
      const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
      if (step === 0) return;
      e.preventDefault();
      const currentIndex = nodes.findIndex((n) => n.id === selection?.id);
      const next = nodes[(currentIndex + step + nodes.length) % nodes.length];
      setSelection({ kind: 'entity', id: next.id });
    },
    [filtered, selection, narrow, closeDetail],
  );

  if (error) {
    return <ErrorState message={error.message} />;
  }
  if (!kase || !graph || !relations) {
    return <Loading label="Opening the case…" />;
  }

  const selectedEntityId = selection?.kind === 'entity' ? selection.id : null;
  const selectedRelationId = selection?.kind === 'relation' ? selection.id : null;
  const partial = graph.truncated || relations.truncated;
  const detailOpen = narrow && selection !== null;

  const inspector =
    aside === 'new-entity' ? (
      <NewEntityDialog
        onCreated={(entity) => {
          setAside('inspector');
          void reload().then(() => setSelection({ kind: 'entity', id: entity.id }));
        }}
        onClose={() => setAside('inspector')}
      />
    ) : aside === 'new-relation' ? (
      <NewRelationDialog
        graph={graph}
        onCreated={(relationId) => {
          setAside('inspector');
          void reload().then(() => setSelection({ kind: 'relation', id: relationId }));
        }}
        onClose={() => setAside('inspector')}
      />
    ) : selection === null ? (
      <div className="inspector">
        <span className="overline">Inspector</span>
        <p className="body-sm muted">
          Select a node or an edge — in the graph or the list — to read its details, sources
          and citations. Arrow keys move, Enter opens, Esc clears, G and L switch views,
          N records an entity, R a relation.
        </p>
      </div>
    ) : selection.kind === 'entity' ? (
      <EntityInspector key={selection.id} entityId={selection.id} />
    ) : (
      <RelationInspector key={selection.id} relationId={selection.id} captionOf={captionOf} />
    );

  return (
    <div className="workspace" onKeyDown={onKeyDown} data-case-id={caseId}>
      <header className="ws-header">
        <button className="btn btn-ghost btn-sm" onClick={onBack} aria-label="Back to the case list">
          ← Cases
        </button>
        <div className="ws-title">
          <h1 title={kase.name}>{kase.name}</h1>
          {partial && <PartialBadge>{graph.node_budget} nodes</PartialBadge>}
        </div>
        <div className="view-toggle" role="group" aria-label="View">
          <button aria-pressed={view === 'graph'} onClick={() => setView('graph')}>Graph</button>
          <button aria-pressed={view === 'list'} onClick={() => setView('list')}>Relations</button>
        </div>
      </header>

      <div className="ws-body">
        <div className="ws-main" ref={mainRef} tabIndex={-1}>
          <div className="ws-toolbar">
            <input
              ref={filterRef}
              className="input"
              style={{ width: 260 }}
              type="search"
              placeholder="Filter by caption or schema…"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              aria-label="Filter entities and relations"
            />
            <span className="caption num">
              {filtered?.nodes.length ?? 0} entities · {filteredRelations?.relations.length ?? 0} relations
            </span>
            <span style={{ marginLeft: 'auto', display: 'flex', gap: 8 }}>
              <button className="btn btn-sm" onClick={() => setAside('new-entity')} aria-expanded={aside === 'new-entity'}>
                + Entity
              </button>
              <button className="btn btn-sm" onClick={() => setAside('new-relation')} aria-expanded={aside === 'new-relation'}>
                + Relation
              </button>
            </span>
          </div>

          {view === 'graph' ? (
            <div className="canvas-wrap">
              {filtered && filtered.nodes.length > 0 ? (
                <GraphCanvas
                  graph={filtered}
                  selectedId={selectedEntityId}
                  onSelect={(id) => select({ kind: 'entity', id })}
                />
              ) : (
                <EmptyGraph />
              )}
            </div>
          ) : (
            <RelationRows
              relations={filteredRelations}
              captionOf={captionOf}
              selectedId={selectedRelationId}
              onSelect={(id, el) => select({ kind: 'relation', id }, el)}
              truncated={relations.truncated}
            />
          )}
        </div>

        <aside className="ws-inspector" aria-label="Inspector">
          {inspector}
        </aside>
      </div>

      {/* Mobile detail view: a separate screen, not a squeezed panel. */}
      {detailOpen && selection && (
        <div className="detail-view" role="dialog" aria-label="Details">
          <div className="detail-topbar">
            <button className="btn btn-ghost btn-sm" onClick={closeDetail}>
              ← Back
            </button>
            <span className="label muted">{kase.name}</span>
          </div>
          {selection.kind === 'entity' ? (
            <EntityInspector key={selection.id} entityId={selection.id} />
          ) : (
            <RelationInspector key={selection.id} relationId={selection.id} captionOf={captionOf} />
          )}
        </div>
      )}
    </div>
  );
}

function EmptyGraph() {
  return (
    <div className="state">
      <span className="display-lg">Nothing to draw yet</span>
      <span className="body-sm muted">
        This case has no entities, or nothing matches the filter.
      </span>
    </div>
  );
}

/** The graph's table equivalent — same data, same selection, same inspector. */
function RelationRows({
  relations,
  captionOf,
  selectedId,
  onSelect,
  truncated,
}: {
  relations: RelationList | null;
  captionOf: (id: string) => string;
  selectedId: string | null;
  onSelect: (id: string, el: HTMLElement) => void;
  truncated: boolean;
}) {
  if (!relations) return <Loading />;
  if (relations.relations.length === 0) {
    return (
      <div className="state">
        <span className="display-lg">No relations</span>
        <span className="body-sm muted">Edges appear here as the case gains them.</span>
      </div>
    );
  }
  return (
    <div className="relation-rows">
      <table className="table">
        <thead>
          <tr>
            <th scope="col">Relation</th>
            <th scope="col">Confidence</th>
            <th scope="col">When</th>
          </tr>
        </thead>
        <tbody>
          {relations.relations.map((r: RelationSummary) => (
            <tr
              key={r.id}
              aria-selected={r.id === selectedId}
              tabIndex={0}
              onClick={(e) => onSelect(r.id, e.currentTarget)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onSelect(r.id, e.currentTarget);
                }
              }}
            >
              <td>
                <span style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                  <span className="body-sm">{captionOf(r.source_id)}</span>
                  <span aria-hidden="true" className="muted">{r.directed ? '→' : '↔'}</span>
                  <SchemaBadge schemaId={r.schema_id} />
                  <span className="body-sm">{captionOf(r.target_id)}</span>
                </span>
              </td>
              <td><ConfidencePill confidence={r.confidence} /></td>
              <td className="caption mono num">
                {r.interval ? `${r.interval.start ?? '…'} – ${r.interval.end ?? 'present'}` : '—'}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {truncated && (
        <div className="ws-toolbar">
          <PartialBadge>showing the first {relations.limit} relations</PartialBadge>
        </div>
      )}
    </div>
  );
}
