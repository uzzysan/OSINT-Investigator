/** The graph canvas: SVG nodes and edges laid out once, deterministically.
 *
 * Design system 10.6: node fill is the schema hue, size is degree (clamped
 * 2.5×), the selected node is the only element allowed a glow, directed
 * edges carry an arrowhead, undirected ones don't, labels sit below nodes
 * with the identifying value in mono, and the layout never moves on its
 * own. The relations list view is the canvas's table equivalent. */

import { useMemo } from 'react';
import type { Graph, GraphNode } from './types';
import { schemaVar } from './ui';

const WIDTH = 960;
const HEIGHT = 640;

interface Positioned extends GraphNode {
  x: number;
  y: number;
}

/** Deterministic layout: concentric rings by traversal depth around the
 * case-wide start (or the single root of a neighbourhood view). Same data,
 * same picture, every time — no simulation, no drift. */
function layout(nodes: GraphNode[], edges: Graph['edges']): Positioned[] {
  const degree = new Map<string, number>();
  for (const edge of edges) {
    degree.set(edge.source_id, (degree.get(edge.source_id) ?? 0) + 1);
    degree.set(edge.target_id, (degree.get(edge.target_id) ?? 0) + 1);
  }
  const byDepth = new Map<number, GraphNode[]>();
  for (const node of nodes) {
    const depth = Math.min(node.depth, 3);
    if (!byDepth.has(depth)) byDepth.set(depth, []);
    byDepth.get(depth)!.push(node);
  }

  const positioned: Positioned[] = [];
  for (const [depth, group] of [...byDepth.entries()].sort((a, b) => a[0] - b[0])) {
    const base = depth === 0 ? 0 : 120 * depth + 40;
    // A ring must be wide enough that its nodes (and their labels) do not
    // overlap — the case-wide view puts every node at depth 0, so this is
    // what keeps a populated case from piling up in the centre.
    const ringRadius = Math.max(base, (group.length * 110) / (2 * Math.PI));
    const count = group.length;
    group.forEach((node, i) => {
      if (count === 1) {
        positioned.push({ ...node, x: WIDTH / 2, y: HEIGHT / 2 });
        return;
      }
      // Even angular spread; successive depth rings offset by half a step
      // so no two nodes sit on the same ray.
      const offset = depth * (Math.PI / count) * 0.5;
      const angle = (2 * Math.PI * i) / count + offset - Math.PI / 2;
      positioned.push({
        ...node,
        x: WIDTH / 2 + ringRadius * Math.cos(angle),
        y: HEIGHT / 2 + ringRadius * Math.sin(angle) * 0.8,
      });
    });
  }
  return positioned;
}

export function GraphCanvas({
  graph,
  selectedId,
  onSelect,
}: {
  graph: Graph;
  selectedId: string | null;
  onSelect: (id: string) => void;
}) {
  const positioned = useMemo(() => layout(graph.nodes, graph.edges), [graph]);
  const byId = useMemo(() => new Map(positioned.map((n) => [n.id, n])), [positioned]);
  const degree = useMemo(() => {
    const map = new Map<string, number>();
    for (const edge of graph.edges) {
      map.set(edge.source_id, (map.get(edge.source_id) ?? 0) + 1);
      map.set(edge.target_id, (map.get(edge.target_id) ?? 0) + 1);
    }
    return map;
  }, [graph]);
  const maxDegree = Math.max(1, ...degree.values());

  return (
    <svg
      className="graph-svg"
      viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label={`Graph with ${graph.nodes.length} entities and ${graph.edges.length} relations`}
    >
      <defs>
        <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
          <path d="M 0 1 L 9 5 L 0 9 z" fill="var(--line-strong)" />
        </marker>
        <filter id="halo" x="-60%" y="-60%" width="220%" height="220%">
          <feGaussianBlur stdDeviation="8" result="blur" />
          <feMerge>
            <feMergeNode in="blur" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
        </filter>
      </defs>

      {graph.edges.map((edge) => {
        const source = byId.get(edge.source_id);
        const target = byId.get(edge.target_id);
        if (!source || !target) return null;
        return (
          <g key={edge.id}>
            <line
              x1={source.x}
              y1={source.y}
              x2={target.x}
              y2={target.y}
              stroke="var(--line-strong)"
              strokeWidth={1.5}
              markerEnd={edge.directed ? 'url(#arrow)' : undefined}
            />
            <text
              className="edge-label"
              x={(source.x + target.x) / 2}
              y={(source.y + target.y) / 2 - 4}
              textAnchor="middle"
            >
              {edge.caption}
            </text>
          </g>
        );
      })}

      {positioned.map((node) => {
        const r = 16 + 12 * ((degree.get(node.id) ?? 0) / maxDegree);
        const selected = node.id === selectedId;
        return (
          <g
            key={node.id}
            className={`graph-node${selected ? ' selected' : ''}`}
            onClick={() => onSelect(node.id)}
            role="button"
            aria-pressed={selected}
            aria-label={`${node.schema_id} ${node.caption}`}
            tabIndex={0}
            onKeyDown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') onSelect(node.id);
            }}
          >
            {selected && (
              <circle
                className="halo"
                cx={node.x}
                cy={node.y}
                r={r + 10}
                fill="none"
                stroke="var(--accent)"
                strokeWidth={2}
                filter="url(#halo)"
              />
            )}
            <circle
              className="body"
              cx={node.x}
              cy={node.y}
              r={r}
              fill={schemaVar(node.schema_id)}
              stroke={selected ? 'var(--accent)' : confidenceStroke(node.confidence)}
              strokeWidth={selected ? 2 : 1.5}
              strokeDasharray={confidenceDash(node.confidence)}
            />
            <text className="graph-label" x={node.x} y={node.y + r + 14} textAnchor="middle">
              {clip(node.caption, 24)}
            </text>
            <text className="graph-sub" x={node.x} y={node.y + r + 28} textAnchor="middle">
              {node.schema_id}
            </text>
          </g>
        );
      })}
    </svg>
  );
}

/** Confidence is never colour alone: border style carries it (10.5). */
function confidenceStroke(confidence: string): string {
  return confidence === 'confirmed' ? 'var(--success)' : 'var(--line-strong)';
}
function confidenceDash(confidence: string): string | undefined {
  if (confidence === 'probable') return '4 3';
  if (confidence === 'hypothesis') return '1 3';
  return undefined;
}

function clip(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}
