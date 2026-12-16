/** Fetch client for the REST surface. Refusals arrive as RFC 9457 problem
 * bodies whose `detail` and `fix` the UI surfaces verbatim — the service
 * layer wrote them for exactly this. */

import type {
  Case,
  CaseList,
  Citation,
  Entity,
  Graph,
  Relation,
  RelationList,
  Source,
  SourceList,
} from './types';

export class ApiProblem extends Error {
  readonly status: number;
  readonly fix?: string;
  readonly field?: string;

  constructor(status: number, body: Record<string, unknown>) {
    super(String(body.detail ?? body.title ?? 'Request failed'));
    this.name = 'ApiProblem';
    this.status = status;
    this.fix = typeof body.fix === 'string' ? body.fix : undefined;
    this.field = typeof body.field === 'string' ? body.field : undefined;
  }
}

async function api<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`/api/v1${path}`, {
    ...init,
    headers: init?.body ? { 'content-type': 'application/json' } : undefined,
  });
  if (!response.ok) {
    const body = await response.json().catch(() => ({}));
    throw new ApiProblem(response.status, body as Record<string, unknown>);
  }
  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

export const client = {
  cases: (params = '') => api<CaseList>(`/cases${params}`),
  case: (id: string) => api<Case>(`/cases/${id}`),
  createCase: (body: { name: string; description?: string }) =>
    api<Case>('/cases', { method: 'POST', body: JSON.stringify(body) }),

  graph: (caseId: string, params = '') => api<Graph>(`/cases/${caseId}/graph${params}`),
  neighbours: (entityId: string, params = '') =>
    api<Graph>(`/entities/${entityId}/neighbours${params}`),

  entity: (id: string) => api<Entity>(`/entities/${id}`),
  createEntity: (caseId: string, body: Record<string, unknown>) =>
    api<Entity>(`/cases/${caseId}/entities`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  relations: (caseId: string, params = '') =>
    api<RelationList>(`/cases/${caseId}/relations${params}`),
  relation: (id: string) => api<Relation>(`/relations/${id}`),
  createRelation: (caseId: string, body: Record<string, unknown>) =>
    api<Relation>(`/cases/${caseId}/relations`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  sources: (caseId: string, params = '') => api<SourceList>(`/cases/${caseId}/sources${params}`),
  createSource: (caseId: string, body: Record<string, unknown>) =>
    api<Source>(`/cases/${caseId}/sources`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  cite: (body: Record<string, unknown>) =>
    api<Citation>('/citations', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
};
