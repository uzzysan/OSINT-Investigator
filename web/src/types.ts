/** Wire types of the REST surface the workspace consumes (06-http-api.md). */

export type Confidence = 'confirmed' | 'probable' | 'hypothesis';

export interface Case {
  id: string;
  slug: string;
  name: string;
  description: string | null;
  color: string | null;
  status: 'active' | 'archived';
  created_at: string;
  updated_at: string;
}

export interface CaseList {
  cases: Case[];
  truncated: boolean;
  limit: number;
  offset: number;
}

export interface PropertyValue {
  prop: string;
  ptype: string;
  seq: number;
  value: string;
  value_norm: string | null;
  source_id: string | null;
}

export interface PropertyWarning {
  prop: string;
  value: string;
  code: string;
  message: string;
}

export interface Citation {
  id: number;
  source_id: string;
  note: string | null;
  created_at: string;
}

export interface Citations {
  items: Citation[];
  truncated: boolean;
}

export interface EntitySummary {
  id: string;
  case_id: string;
  schema_id: string;
  caption: string;
  confidence: Confidence;
  created_at: string;
}

export interface Entity extends EntitySummary {
  properties: PropertyValue[];
  tags: string[];
  warnings: PropertyWarning[];
  citations: Citations;
}

export interface Interval {
  start: string | null;
  end: string | null;
  precision: string;
}

export interface RelationSummary {
  id: string;
  case_id: string;
  schema_id: string;
  source_id: string;
  target_id: string;
  directed: boolean;
  caption: string;
  confidence: Confidence;
  interval: Interval | null;
}

export interface Relation extends RelationSummary {
  properties: PropertyValue[];
  warnings: PropertyWarning[];
  citations: Citations;
}

export interface RelationList {
  relations: RelationSummary[];
  truncated: boolean;
  limit: number;
  offset: number;
}

export interface Source {
  id: string;
  case_id: string;
  kind: string;
  title: string | null;
  url: string | null;
  excerpt: string | null;
  retrieved_at: string | null;
  created_at: string;
}

export interface SourceUsage {
  source: Source;
  citations: Citations;
  citation_count: number;
}

export interface SourceList {
  sources: SourceUsage[];
  truncated: boolean;
  limit: number;
  offset: number;
}

export interface GraphNode extends EntitySummary {
  depth: number;
}

export interface GraphEdge {
  id: string;
  schema_id: string;
  source_id: string;
  target_id: string;
  directed: boolean;
  caption: string;
  confidence: Confidence;
}

export interface Graph {
  nodes: GraphNode[];
  edges: GraphEdge[];
  truncated: boolean;
  node_budget: number;
}
