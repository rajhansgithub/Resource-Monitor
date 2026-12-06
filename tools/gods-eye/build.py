import re, base64, subprocess, urllib.request, os, sys
# Rebuild res/gods-eye/gods-eye-view.html from gods-eye-view.src.html (run in tools/gods-eye/):
#   npm i three@0.160.0 esbuild@0.24.2 && python3 build.py
# Inlines three.js + latin Barlow Condensed / JetBrains Mono so the page works offline.
os.chdir(os.path.dirname(os.path.abspath(__file__)))
SRC='gods-eye-view.src.html'; T3=os.path.abspath('node_modules/three')
html=open(SRC).read()
# 0 · app build: no personal sample numbers; the app's live feed fills them in
import re as _re
html,n=_re.subn(r"const PC = \{.*?\n\};", "const PC = {\n  gpu: '', driver: '', build: '',\n  todayDown: 0, todayUp: 0, peak: 0,\n  apps: [['system', 1]],\n  ram: [0, 0]\n};", html, count=1, flags=_re.S); assert n==1
html=html.replace('162.30<small>GB · 11-24</small>','–<small>GB</small>')
html,n=_re.subn(r'(<div class="apps" id="tApps">Top talkers <span class="tag t-pc">PC</span><br>).*?(</div>)', r'\1–\2', html, count=1); assert n==1
# 1 · fonts: keep latin only, inline woff2
css=open('fonts.css').read()
blocks=re.findall(r'/\* ([a-z-]+) \*/\s*(@font-face\s*\{[^}]*\})', css)
out=[]
for sub,b in blocks:
    if sub!='latin': continue
    url=re.search(r'url\((https://[^)]+)\)',b).group(1)
    data=urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0'})).read()
    out.append(b.replace(url,'data:font/woff2;base64,'+base64.b64encode(data).decode()))
fontcss='\n'.join(out)
html=re.sub(r'<link rel="preconnect"[^>]*>\s*','',html)
html=re.sub(r'<link href="https://fonts.googleapis.com[^>]*>','<style>'+fontcss+'</style>',html)
# 2 · bundle module script
m=re.search(r'<script type="module">(.*?)</script>',html,re.S)
open('entry.js','w').write(m.group(1))
open('plug.js','w').write("""import * as esbuild from 'esbuild';
const T3 = %r;
await esbuild.build({entryPoints: ['entry.js'], bundle: true, format: 'esm', minify: true, outfile: 'bundle.js', legalComments: 'none',
  plugins: [{name: 'three', setup(b) { b.onResolve({filter: /^three($|\\/)/}, a => ({path: a.path === 'three' ? T3 + '/build/three.module.js' : T3 + '/examples/jsm/' + a.path.slice('three/addons/'.length)})); }}]});
""" % T3)
subprocess.run(['node','plug.js'],check=True)
bundle=open('bundle.js').read().replace('</script','<\\/script')
html=html[:m.start()]+'<script type="module">'+bundle+'</script>'+html[m.end():]
html=re.sub(r'<script type="importmap">.*?</script>\s*','',html,flags=re.S)
assert 'cdn.jsdelivr' not in html and 'googleapis' not in html, 'external refs left'
open('../../res/gods-eye/gods-eye-view.html','w').write(html); print(len(html))
