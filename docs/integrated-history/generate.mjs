import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
const root = dirname(fileURLToPath(import.meta.url));
export function generate(source) {
  if (source.includes('\u2014')) throw new Error('U+2014 is not allowed in history.md');
  const sections = {};
  let lang, entry;
  for (const line of source.replace(/\r\n/g, '\n').split('\n')) {
    if (!line.trim() || line === '# Wayglass · Integrated history') continue;
    const l = /^## (ko|en|ja)$/.exec(line);
    if (l) {
      lang = l[1]; entry = undefined;
      if (sections[lang]) throw new Error('duplicate language');
      sections[lang] = []; continue;
    }
    const h = /^### (E\d{2}) · (.+)$/.exec(line);
    if (h && lang) {
      entry = { id:h[1], title:h[2], body:[] };
      sections[lang].push(entry); continue;
    }
    if (!entry || /[<>]/.test(line) || /^(#|\s*[-*]|\s*`)/.test(line)) throw new Error('unsupported Markdown');
    entry.body.push(line);
  }
  const ids = 'E01,E02,E03,E04';
  for (const key of ['ko','en','ja']) {
    if (sections[key]?.map(x=>x.id).join(',') !== ids || sections[key].some(x=>!x.body.length)) throw new Error('missing or reordered evidence');
  }
  const q = JSON.stringify;
  const markup = Object.entries(sections).map(([key, items]) =>
    '  <article id='+q(key)+' lang='+q(key)+'><h2>{'+q(({ko:'한국어',en:'English',ja:'日本語'})[key])+'}</h2>\n'+items.map(x=>
      '    <section id='+q(key+'-'+x.id)+'><h3>{'+q(x.title)+'}</h3>'+x.body.map(p=>'<p>{'+q(p)+'}</p>').join('')+'</section>'
    ).join('\n')+'\n  </article>').join('\n');
  return '// Generated from history.md; do not edit.\nimport { h } from "./view";\nexport const history = <main id="content"><h1>Wayglass · Integrated history</h1>\n'+markup+'\n</main>;\n';
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const out = resolve(root,'generated/history.tsx');
  const result = generate(readFileSync(resolve(root,'history.md'),'utf8'));
  mkdirSync(dirname(out),{recursive:true});
  writeFileSync(out,result);
}
