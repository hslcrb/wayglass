type Node = { tag: string; props: Record<string, unknown> | null; children: (Node | string)[] };
export namespace h { export namespace JSX {
  export type Element = Node;
  export interface IntrinsicElements { [name: string]: Record<string, unknown> }
} }
export function h(tag: string, props: Record<string, unknown> | null, ...children: (Node | string)[]): Node {
  return {tag,props,children};
}
const escape = (s: unknown) => String(s).replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]!));
export function render(n: Node | string): string {
  if (typeof n === 'string') return escape(n);
  if (!['main','article','h1','section','h2','h3','p'].includes(n.tag)) throw new Error('invalid tag');
  const attrs = Object.entries(n.props ?? {}).map(([k,v]) => {
    if (!['lang','id'].includes(k)) throw new Error('invalid attribute');
    return ' '+k+'="'+escape(v)+'"';
  }).join('');
  return '<'+n.tag+attrs+'>'+n.children.map(render).join('')+'</'+n.tag+'>';
}
