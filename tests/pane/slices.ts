// A chart is drawn as one Raster a turn, so that the pointer can light one
// turn (#80). The tests of what a chart shows read it whole: `whole(tree)`
// is the tree with every row of slices put back into the Raster it was cut
// from, `joined(tree)` those charts by key.
import type { RenderElement, RenderNode } from 'claude-code';
import { toBase64 } from '../../plugin/hooks/charts';

export type Node = { type: string; props?: Record<string, unknown>; children?: RenderNode[] };
export type Joined = { cells: string; columns: number; rows: number };

const isNode = (n: unknown): n is Node => n !== null && typeof n === 'object' && typeof (n as Node).type === 'string' && (n as Node).type !== 'engine';

/** The Raster of a slice: a Box that holds it alone, both under `<chart>:<turn>`. */
function sliceOf(n: unknown): { key: string; box: Node; raster: Node } | null {
  if (!isNode(n) || n.type !== 'Box') return null;
  const m = /^(.+):\d+$/.exec(String(n.props?.key));
  const [raster, more] = n.children ?? [];
  if (m === null || !isNode(raster) || raster.type !== 'Raster' || more !== undefined) return null;
  return raster.props?.key === n.props?.key ? { key: m[1]!, box: n, raster } : null;
}

function join(key: string, slices: Node[]): Node {
  const parts = slices.map((n) => ({ cells: Buffer.from(n.props?.cells as string, 'base64'), columns: n.props?.columns as number, rows: n.props?.rows as number }));
  const rows = parts[0]!.rows;
  const columns = parts.reduce((n, p) => n + p.columns, 0);
  const out = new Uint8Array(rows * columns * 12);
  let at = 0;
  for (let r = 0; r < rows; r++) {
    for (const p of parts) {
      const row = p.cells.subarray(r * p.columns * 12, (r + 1) * p.columns * 12);
      out.set(row, at);
      at += row.length;
    }
  }
  return { type: 'Raster', props: { key, columns, rows, cells: toBase64(out) } };
}

export function whole<T extends RenderNode | undefined>(tree: T): T {
  if (!isNode(tree) || tree.children === undefined) return tree;
  const slices = tree.children.map(sliceOf);
  if (slices.length > 0 && slices.every((s) => s !== null && s.key === slices[0]!.key)) return join(slices[0]!.key, slices.map((s) => s!.raster)) as unknown as T;
  const out: Node = { ...(tree as Node), children: tree.children.map((c) => whole(c)) };
  return out as unknown as T;
}

export function joined(tree: RenderElement): Map<string, Joined> {
  const out = new Map<string, Joined>();
  const walk = (n: unknown): void => {
    if (!isNode(n)) return;
    if (n.type === 'Raster') out.set(String(n.props?.key), { cells: n.props?.cells as string, columns: n.props?.columns as number, rows: n.props?.rows as number });
    for (const c of n.children ?? []) walk(c);
  };
  walk(whole(tree));
  return out;
}
