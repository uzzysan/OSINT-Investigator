/** The one inspector both views open. An Entity selection shows identity,
 * properties, tags and sources; a Relation selection shows the
 * subject → relation → object flow with its citation and source. */

import { useEffect, useState } from 'react';
import { client } from './api';
import type { Entity, Relation } from './types';
import { ConfidencePill, ErrorState, Loading, SchemaBadge, UnsourcedMark } from './ui';

function CitationList({ citations }: { citations: { items: { id: number; source_id: string; note: string | null }[]; truncated: boolean } }) {
  if (citations.items.length === 0) {
    return (
      <div className="body-sm muted" style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
        <UnsourcedMark /> no source cites this yet
      </div>
    );
  }
  return (
    <ul style={{ margin: 0, padding: 0, listStyle: 'none', display: 'flex', flexDirection: 'column', gap: 4 }}>
      {citations.items.map((c) => (
        <li key={c.id} className="body-sm">
          <span className="mono muted">source {c.source_id.slice(0, 8)}…</span>
          {c.note && <span className="caption"> — {c.note}</span>}
        </li>
      ))}
      {citations.truncated && <li className="caption">more citations not shown</li>}
    </ul>
  );
}

export function EntityInspector({ entityId }: { entityId: string }) {
  const [entity, setEntity] = useState<Entity | null>(null);
  const [error, setError] = useState<Error | null>(null);

  useEffect(() => {
    let alive = true;
    client
      .entity(entityId)
      .then((e) => alive && setEntity(e))
      .catch((err) => alive && setError(err));
    return () => {
      alive = false;
    };
  }, [entityId]);

  if (error) return <ErrorState message={error.message} />;
  if (!entity) return <Loading label="Reading entity…" />;

  return (
    <div className="inspector">
      <div className="inspector-group">
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <SchemaBadge schemaId={entity.schema_id} />
          <ConfidencePill confidence={entity.confidence} />
        </div>
        <h2 title={entity.caption}>{entity.caption}</h2>
        <span className="mono caption">{entity.id}</span>
      </div>

      <div className="inspector-group">
        <span className="overline">Properties</span>
        {entity.properties.length === 0 && <span className="body-sm muted">No values recorded.</span>}
        {entity.properties.map((p) => (
          <dl className="kv" key={`${p.prop}:${p.seq}`}>
            <dt>{p.prop}</dt>
            <dd>
              {p.value}
              {p.value_norm && p.value_norm !== p.value && (
                <span className="mono caption" style={{ display: 'block' }}>{p.value_norm}</span>
              )}
              {!p.source_id && <UnsourcedMark />}
            </dd>
          </dl>
        ))}
        {entity.warnings.map((w, i) => (
          <span key={i} className="caption" style={{ color: 'var(--warning)' }}>
            {w.message}
          </span>
        ))}
      </div>

      {entity.tags.length > 0 && (
        <div className="inspector-group">
          <span className="overline">Tags</span>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {entity.tags.map((tag) => (
              <span key={tag} className="badge" style={{ '--badge-c': 'var(--accent)' } as React.CSSProperties}>
                {tag}
              </span>
            ))}
          </div>
        </div>
      )}

      <div className="inspector-group">
        <span className="overline">Sources</span>
        <CitationList citations={entity.citations} />
      </div>
    </div>
  );
}

/** Edge selection, from either view, lands here: subject → relation →
 * object, the citation and the source. */
export function RelationInspector({ relationId, captionOf }: { relationId: string; captionOf: (id: string) => string }) {
  const [relation, setRelation] = useState<Relation | null>(null);
  const [error, setError] = useState<Error | null>(null);

  useEffect(() => {
    let alive = true;
    client
      .relation(relationId)
      .then((r) => alive && setRelation(r))
      .catch((err) => alive && setError(err));
    return () => {
      alive = false;
    };
  }, [relationId]);

  if (error) return <ErrorState message={error.message} />;
  if (!relation) return <Loading label="Reading relation…" />;

  return (
    <div className="inspector">
      <div className="inspector-group">
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <SchemaBadge schemaId={relation.schema_id} />
          <ConfidencePill confidence={relation.confidence} />
        </div>
        <div className="flow">
          <span>{captionOf(relation.source_id)}</span>
          <span className="arrow" aria-hidden="true">{relation.directed ? '→' : '↔'}</span>
          <span>{relation.caption}</span>
          <span className="arrow" aria-hidden="true">{relation.directed ? '→' : '↔'}</span>
          <span>{captionOf(relation.target_id)}</span>
        </div>
        <span className="mono caption">{relation.id}</span>
      </div>

      {relation.interval && (
        <div className="inspector-group">
          <span className="overline">Valid</span>
          <span className="body-sm">
            {relation.interval.start ?? '…'} → {relation.interval.end ?? 'present'}{' '}
            <span className="caption">({relation.interval.precision})</span>
          </span>
        </div>
      )}

      {relation.properties.length > 0 && (
        <div className="inspector-group">
          <span className="overline">Properties</span>
          {relation.properties.map((p) => (
            <dl className="kv" key={`${p.prop}:${p.seq}`}>
              <dt>{p.prop}</dt>
              <dd>
                {p.value}
                {!p.source_id && <UnsourcedMark />}
              </dd>
            </dl>
          ))}
        </div>
      )}

      <div className="inspector-group">
        <span className="overline">Sources</span>
        <CitationList citations={relation.citations} />
      </div>
    </div>
  );
}
