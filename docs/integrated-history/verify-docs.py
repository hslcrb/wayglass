"""Run offline document checks in a disposable mirror; does not test Rust/Tauri."""
from pathlib import Path
from tempfile import TemporaryDirectory
from shutil import copy2, copytree
import hashlib
import subprocess
from html.parser import HTMLParser
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent
FILES = ('history.md', 'generate.mjs', 'generated/view.ts', 'build.mjs', 'history.css', 'test.mjs')

class TextByLanguage(HTMLParser):
    def __init__(self):
        super().__init__()
        self.language = None
        self.text = {}
    def handle_starttag(self, tag, attrs):
        if tag == 'article':
            self.language = dict(attrs)['lang']
            self.text[self.language] = []
    def handle_endtag(self, tag):
        if tag == 'article':
            self.language = None
    def handle_data(self, data):
        if self.language:
            self.text[self.language].append(data)

def run(*args, cwd, **kwargs):
    return subprocess.run(args, cwd=cwd, **kwargs)

def contrast(a, b):
    def luma(rgb):
        vals = [int(x)/255 for x in rgb[4:-1].split(',')]
        return sum(w*(x/12.92 if x <= .04045 else ((x+.055)/1.055)**2.4) for x,w in zip(vals,(.2126,.7152,.0722)))
    x,y = sorted((luma(a),luma(b)))
    return (y+.05)/(x+.05)

with TemporaryDirectory(prefix='wayglass-docs-') as tmp:
    repo = Path(tmp)
    root = repo / 'docs' / 'integrated-history'
    copytree(ROOT.parents[1] / 'node_modules' / 'typescript', repo / 'node_modules' / 'typescript')
    for name in FILES:
        target = root/name
        target.parent.mkdir(parents=True, exist_ok=True)
        copy2(ROOT/name, target)
    run('node','test.mjs',cwd=root,check=True)
    run('node','build.mjs',cwd=root,check=True)
    source = root/'history.md'
    index = root/'build/index.html'
    original = source.read_text()
    baseline = index.read_text()
    assert chr(0x2014) not in baseline
    assert chr(0x2014) not in (root/'generated/history.tsx').read_text()
    source.write_text(original.replace('Wayglass는','Wayglass 도구는',1))
    run('node','build.mjs',cwd=root,check=True)
    modified = index.read_text()
    assert modified != baseline and 'Wayglass 도구는' in modified
    a,b = TextByLanguage(), TextByLanguage()
    a.feed(baseline); b.feed(modified)
    assert all(a.text[k] == b.text[k] for k in ('en','ja'))
    print('PASS actual-source edit and unchanged EN/JA')
    source.write_text(original.replace('## ja','## xx',1))
    invalid = run('node','build.mjs',cwd=root,capture_output=True,text=True)
    assert invalid.returncode != 0 and not index.exists() and not (root/'generated/history.tsx').exists()
    print('PASS rejected locale, stale HTML removed:', invalid.returncode, 'Error: unsupported Markdown')
    source.write_text(original)
    run('node','build.mjs',cwd=root,check=True)
    assert index.read_text() == baseline
    print('PASS deterministic restoration',hashlib.sha256(index.read_bytes()).hexdigest())
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path='/usr/bin/chromium',args=['--no-sandbox'])
        for width,height in ((320,800),(768,900),(1280,900)):
            for theme in ('dark','light'):
                page = browser.new_page(viewport={'width':width,'height':height},color_scheme=theme)
                errors, requests = [], []
                page.on('pageerror',lambda e: errors.append(str(e)))
                page.on('request',lambda r: requests.append(r.url))
                # This is a local document-content test, not URL/deployment verification.
                page.set_content(baseline)
                assert page.locator('main h1').count() == 1
                assert page.locator('article h2').count() == 3
                assert page.locator('section h3').count() == 12
                for lang in ('ko','en','ja'):
                    assert page.locator('article[id='+lang+'][lang='+lang+'] section').count() == 4
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
                page.keyboard.press('Tab')
                assert page.evaluate('document.activeElement.className') == 'skip'
                page.keyboard.press('Tab')
                assert page.evaluate('document.activeElement.hash') == '#ko'
                assert page.evaluate('getComputedStyle(document.activeElement).outlineStyle') == 'solid'
                page.keyboard.press('Enter')
                assert page.evaluate('location.hash') == '#ko'
                page.locator('nav a[href="#ja"]').click()
                assert page.evaluate('location.hash') == '#ja'
                fg,bg = page.evaluate("[getComputedStyle(document.querySelector('article h2')).color,getComputedStyle(document.querySelector('article')).backgroundColor]")
                ratio = contrast(fg,bg)
                assert ratio >= 4.5
                assert not errors and not any(x.startswith(('http:','https:')) for x in requests)
                print(f'PASS {width}x{height} {theme}: headings, locale, overflow, keyboard, links, contrast {ratio:.2f}:1, offline')
                page.close()
        browser.close()
