/** Shared UI atoms: badges, pills and the three list states. */

import type { ReactNode } from 'react';
import type { Confidence } from './types';

/** Schema hue as a CSS custom property name; unknown schemas fall to --s-default. */
export function schemaVar(schemaId: string): string {
  const key = schemaId.toLowerCase();
  const known = [
    'person', 'company', 'address', 'phone', 'email',
    'website', 'account', 'vehicle', 'document',
  ];
  return known.includes(key) ? `var(--s-${key})` : 'var(--s-default)';
}

export function SchemaBadge({ schemaId }: { schemaId: string }) {
  return (
    <span className="badge" style={{ '--badge-c': schemaVar(schemaId) } as React.CSSProperties}>
      {schemaId}
    </span>
  );
}

export function ConfidencePill({ confidence }: { confidence: Confidence }) {
  return <span className={`pill pill-${confidence}`}>{confidence}</span>;
}

/** The graph always says when it is a partial answer. */
export function PartialBadge({ children }: { children?: ReactNode }) {
  return <span className="pill pill-partial" role="status">partial · {children}</span>;
}

export function UnsourcedMark() {
  return <span className="unsourced-mark">unsourced</span>;
}

export function Loading({ label = 'Loading…' }: { label?: string }) {
  return (
    <div className="state" role="status">
      <span className="spinner" aria-hidden="true" />
      <span className="body-sm">{label}</span>
    </div>
  );
}

export function ErrorState({ message, fix }: { message: string; fix?: string }) {
  return (
    <div className="state state-error" role="alert">
      <span className="heading">Something refused</span>
      <span className="body-sm">{message}</span>
      {fix && <span className="caption">{fix}</span>}
    </div>
  );
}

export function EmptyState({ title, hint }: { title: string; hint?: string }) {
  return (
    <div className="state">
      <span className="display-lg">{title}</span>
      {hint && <span className="body-sm">{hint}</span>}
    </div>
  );
}
