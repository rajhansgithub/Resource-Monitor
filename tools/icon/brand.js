// Brand files for the website and stores, from the same "Pulse Line" geometry as pulse.js / src/logo.rs.
//   node tools/icon/brand.js      (needs Playwright + Chromium for the PNGs)
// Writes docs/brand/logo-dark.svg, logo-light.svg and logo-{dark,light}-{512,1024}.png.
const fs = require('fs'), path = require('path');
const OUT = path.join(__dirname, '..', '..', 'docs', 'brand');
const LOOK = {
  dark: { cpu: '#4FC3F7', ram: '#B39DDB', gpu: '#FF8A65', tile: ['#2C2C2E', '#151516'], edge: 'rgba(255,255,255,.09)', grid: 'rgba(255,255,255,.05)' },
  light: { cpu: '#317999', ram: '#6F6188', gpu: '#9E563F', tile: ['#FBF8F1', '#E7E1D3'], edge: 'rgba(42,38,32,.16)', grid: 'rgba(42,38,32,.07)' },
};
const PTS = [[0.14, 0.56], [0.36, 0.56], [0.43, 0.38], [0.52, 0.76], [0.61, 0.24], [0.69, 0.56], [0.86, 0.56]];

// A 256-unit viewBox: scales cleanly to any size (large-size line weight = 4% of the tile, as pulse.js).
function svg(look) {
  const P = LOOK[look], S = 256, r = S * 0.22, e = S / 96, n = v => +v.toFixed(2);
  const grid = [1, 2, 3].map(i => { const y = n(S * (0.2 + i * 0.18)); return `<line x1="${n(S * 0.12)}" y1="${y}" x2="${n(S * 0.88)}" y2="${y}"/>`; }).join('');
  const pts = PTS.map(p => `${n(p[0] * S)},${n(p[1] * S)}`).join(' ');
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${S} ${S}" width="${S}" height="${S}">
<title>Resource Monitor by Emulsion Labs</title>
<defs>
<linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${P.tile[0]}"/><stop offset="1" stop-color="${P.tile[1]}"/></linearGradient>
<linearGradient id="p" gradientUnits="userSpaceOnUse" x1="${n(PTS[0][0] * S)}" y1="0" x2="${n(PTS[6][0] * S)}" y2="0"><stop offset="0" stop-color="${P.cpu}"/><stop offset=".5" stop-color="${P.ram}"/><stop offset="1" stop-color="${P.gpu}"/></linearGradient>
</defs>
<rect width="${S}" height="${S}" rx="${n(r)}" fill="url(#t)"/>
<rect x="${n(e / 2)}" y="${n(e / 2)}" width="${n(S - e)}" height="${n(S - e)}" rx="${n(r - e / 2)}" fill="none" stroke="${P.edge}" stroke-width="${n(e)}"/>
<g stroke="${P.grid}" stroke-width="2">${grid}</g>
<polyline points="${pts}" fill="none" stroke="url(#p)" stroke-width="${n(S * 0.04)}" stroke-linejoin="round" stroke-linecap="round"/>
</svg>
`;
}

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  for (const look of ['dark', 'light']) fs.writeFileSync(path.join(OUT, `logo-${look}.svg`), svg(look));
  const { chromium } = require('playwright');
  const b = await chromium.launch(), p = await b.newPage();
  for (const look of ['dark', 'light']) for (const S of [512, 1024]) {
    await p.setViewportSize({ width: S, height: S });
    await p.setContent(`<!doctype html><style>html,body{margin:0;background:transparent}svg{display:block;width:${S}px;height:${S}px}</style>${svg(look)}`);
    await p.screenshot({ path: path.join(OUT, `logo-${look}-${S}.png`), omitBackground: true });
  }
  await b.close();
  console.log('wrote', fs.readdirSync(OUT).join(', '));
})();
