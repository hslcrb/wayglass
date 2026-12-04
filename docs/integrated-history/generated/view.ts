export namespace JSX {
  export type Element = string;
  export interface IntrinsicElements { [name: string]: Record<string, unknown> }
}
const escape = (s: unknown) => String(s).replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]!));
export function h(tag: string, props: Record<string, unknown> | null, ...children: string[]): string {
  if (!['main','article','h1','section','h2','p'].includes(tag)) throw new Error('invalid tag');
  const attrs = Object.entries(props ?? {}).map(([k,v]) => {
    if (!['lang','id'].includes(k)) throw new Error('invalid attribute');
    return ' '+k+'="'+escape(v)+'"';
  }).join('');
  return '<'+tag+attrs+'>'+children.map(c => c.startsWith('<') ? c : escape(c)).join('')+'</'+tag+'>';
}
