/** Creation forms for the workspace: an Entity from a Schema, and a
 * Relation between two of the case's Entities. The forms read the schema
 * catalogue from the API and add no rules of their own — required
 * properties, confidence and an optional citing Source, exactly what the
 * service layer validates anyway. */

import { useEffect, useMemo, useState } from 'react';
import { ApiProblem, client } from './api';
import type { Entity, Graph } from './types';
import { ErrorState } from './ui';

interface PropertyDef {
  name: string;
  label?: string;
  required?: boolean;
}

interface EntitySchemaDto {
  id: string;
  label: string;
  is_abstract: boolean;
  properties: PropertyDef[];
}

interface RelationSchemaDto {
  id: string;
  label: string;
  directed: boolean;
  source: { label: string; schemas: string[] };
  target: { label: string; schemas: string[] };
}

interface Catalogue {
  entities: EntitySchemaDto[];
  relations: RelationSchemaDto[];
}

function useCatalogue(): Catalogue | null {
  const [catalogue, setCatalogue] = useState<Catalogue | null>(null);
  useEffect(() => {
    let alive = true;
    fetch('/api/v1/schemas')
      .then((r) => r.json())
      .then((c) => alive && setCatalogue(c))
      .catch(() => alive && setCatalogue({ entities: [], relations: [] }));
    return () => {
      alive = false;
    };
  }, []);
  return catalogue;
}

/** The workspace stamps its case id into a data attribute; the dialogs read
 * it from there so neither dialog needs it threaded through props. */
function caseIdOf(): string {
  return document.querySelector('[data-case-id]')?.getAttribute('data-case-id') ?? '';
}

function PropertyInputs({
  defs,
  values,
  onChange,
}: {
  defs: PropertyDef[];
  values: Record<string, string[]>;
  onChange: (next: Record<string, string[]>) => void;
}) {
  return (
    <>
      {defs.map((def) => (
        <div key={def.name}>
          <label className="label" htmlFor={`prop-${def.name}`}>
            {def.label ?? def.name}
            {def.required && <span className="muted"> (required)</span>}
          </label>
          <input
            id={`prop-${def.name}`}
            className="input"
            style={{ width: '100%' }}
            value={(values[def.name] ?? [''])[0] ?? ''}
            onChange={(e) => onChange({ ...values, [def.name]: [e.target.value] })}
          />
        </div>
      ))}
    </>
  );
}

function ProblemLine({ problem }: { problem: ApiProblem | null }) {
  if (!problem) return null;
  return (
    <span className="field-error body-sm" role="alert">
      {problem.message}
      {problem.fix && <span className="caption" style={{ display: 'block' }}>{problem.fix}</span>}
    </span>
  );
}

const CONFIDENCES = ['confirmed', 'probable', 'hypothesis'];

export function NewEntityDialog({
  onCreated,
  onClose,
}: {
  onCreated: (entity: Entity) => void;
  onClose: () => void;
}) {
  const catalogue = useCatalogue();
  const concrete = useMemo(
    () => catalogue?.entities.filter((s) => !s.is_abstract) ?? [],
    [catalogue],
  );
  const [schemaId, setSchemaId] = useState('');
  const [confidence, setConfidence] = useState('probable');
  const [values, setValues] = useState<Record<string, string[]>>({});
  const [sourceUrl, setSourceUrl] = useState('');
  const [sourceTitle, setSourceTitle] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<ApiProblem | null>(null);

  const schema = concrete.find((s) => s.id === schemaId);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setProblem(null);
    try {
      const properties: Record<string, string[]> = {};
      for (const [prop, list] of Object.entries(values)) {
        const cleaned = list.map((v) => v.trim()).filter(Boolean);
        if (cleaned.length > 0) properties[prop] = cleaned;
      }
      const entity = await client.createEntity(caseIdOf(), {
        schema: schemaId,
        confidence,
        properties,
        ...(sourceUrl.trim()
          ? {
              source: {
                kind: 'url',
                url: sourceUrl.trim(),
                title: sourceTitle.trim() || undefined,
              },
            }
          : {}),
      });
      onCreated(entity);
    } catch (err) {
      setProblem(err as ApiProblem);
    } finally {
      setBusy(false);
    }
  };

  if (!catalogue) {
    return <div className="inspector body-sm muted">Loading schemas…</div>;
  }
  if (concrete.length === 0) {
    return <ErrorState message="The schema catalogue is empty." />;
  }

  return (
    <form className="inspector" onSubmit={submit}>
      <span className="overline">New entity</span>
      <div>
        <label className="label" htmlFor="entity-schema">Schema</label>
        <select
          id="entity-schema"
          className="input"
          style={{ width: '100%' }}
          value={schemaId}
          onChange={(e) => {
            setSchemaId(e.target.value);
            setValues({});
          }}
        >
          <option value="">Choose a schema…</option>
          {concrete.map((s) => (
            <option key={s.id} value={s.id}>{s.label} ({s.id})</option>
          ))}
        </select>
      </div>
      {schema && <PropertyInputs defs={schema.properties} values={values} onChange={setValues} />}
      <div>
        <label className="label" htmlFor="entity-confidence">Confidence</label>
        <select
          id="entity-confidence"
          className="input"
          style={{ width: '100%' }}
          value={confidence}
          onChange={(e) => setConfidence(e.target.value)}
        >
          {CONFIDENCES.map((c) => (
            <option key={c} value={c}>{c}</option>
          ))}
        </select>
      </div>
      <div>
        <label className="label" htmlFor="entity-source-url">Source URL (optional)</label>
        <input
          id="entity-source-url"
          className="input"
          style={{ width: '100%' }}
          value={sourceUrl}
          onChange={(e) => setSourceUrl(e.target.value)}
          placeholder="https://…"
        />
        <input
          className="input"
          style={{ width: '100%', marginTop: 4 }}
          value={sourceTitle}
          onChange={(e) => setSourceTitle(e.target.value)}
          placeholder="Source title (optional)"
          aria-label="Source title"
        />
      </div>
      <ProblemLine problem={problem} />
      <div style={{ display: 'flex', gap: 8 }}>
        <button className="btn btn-primary" type="submit" disabled={busy || !schemaId}>
          {busy ? 'Recording…' : 'Record entity'}
        </button>
        <button className="btn btn-ghost" type="button" onClick={onClose}>Cancel</button>
      </div>
    </form>
  );
}

export function NewRelationDialog({
  graph,
  onCreated,
  onClose,
}: {
  graph: Graph;
  onCreated: (relationId: string) => void;
  onClose: () => void;
}) {
  const catalogue = useCatalogue();
  const [schemaId, setSchemaId] = useState('');
  const [sourceId, setSourceId] = useState('');
  const [targetId, setTargetId] = useState('');
  const [confidence, setConfidence] = useState('probable');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<ApiProblem | null>(null);

  const schema = catalogue?.relations.find((s) => s.id === schemaId);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setProblem(null);
    try {
      const relation = await client.createRelation(caseIdOf(), {
        schema: schemaId,
        source_id: sourceId,
        target_id: targetId,
        confidence,
      });
      onCreated(relation.id);
    } catch (err) {
      setProblem(err as ApiProblem);
    } finally {
      setBusy(false);
    }
  };

  if (!catalogue) {
    return <div className="inspector body-sm muted">Loading schemas…</div>;
  }

  return (
    <form className="inspector" onSubmit={submit}>
      <span className="overline">New relation</span>
      <div>
        <label className="label" htmlFor="relation-schema">Relation schema</label>
        <select
          id="relation-schema"
          className="input"
          style={{ width: '100%' }}
          value={schemaId}
          onChange={(e) => setSchemaId(e.target.value)}
        >
          <option value="">Choose a schema…</option>
          {catalogue.relations.map((s) => (
            <option key={s.id} value={s.id}>{s.label} ({s.id})</option>
          ))}
        </select>
      </div>
      {schema && (
        <span className="caption">
          {schema.source.label} → {schema.target.label}
          {(schema.source.schemas.length > 0 || schema.target.schemas.length > 0) &&
            ` · expects ${schema.source.schemas.join(', ') || 'any'} → ${schema.target.schemas.join(', ') || 'any'}`}
        </span>
      )}
      <div>
        <label className="label" htmlFor="relation-source">Source entity</label>
        <select
          id="relation-source"
          className="input"
          style={{ width: '100%' }}
          value={sourceId}
          onChange={(e) => setSourceId(e.target.value)}
        >
          <option value="">Choose…</option>
          {graph.nodes.map((n) => (
            <option key={n.id} value={n.id}>{n.caption} ({n.schema_id})</option>
          ))}
        </select>
      </div>
      <div>
        <label className="label" htmlFor="relation-target">Target entity</label>
        <select
          id="relation-target"
          className="input"
          style={{ width: '100%' }}
          value={targetId}
          onChange={(e) => setTargetId(e.target.value)}
        >
          <option value="">Choose…</option>
          {graph.nodes.map((n) => (
            <option key={n.id} value={n.id}>{n.caption} ({n.schema_id})</option>
          ))}
        </select>
      </div>
      <div>
        <label className="label" htmlFor="relation-confidence">Confidence</label>
        <select
          id="relation-confidence"
          className="input"
          style={{ width: '100%' }}
          value={confidence}
          onChange={(e) => setConfidence(e.target.value)}
        >
          {CONFIDENCES.map((c) => (
            <option key={c} value={c}>{c}</option>
          ))}
        </select>
      </div>
      <ProblemLine problem={problem} />
      <div style={{ display: 'flex', gap: 8 }}>
        <button
          className="btn btn-primary"
          type="submit"
          disabled={busy || !schemaId || !sourceId || !targetId || sourceId === targetId}
        >
          {busy ? 'Recording…' : 'Record relation'}
        </button>
        <button className="btn btn-ghost" type="button" onClick={onClose}>Cancel</button>
      </div>
    </form>
  );
}
