// アプリのアイコンを packaging/icons/logo.svg から作る（Playwright の Chromium で描く）。
//
//   node scripts/make-icons.js
//
// 作るもの:
// - packaging/windows/Assets/*.png … MSIX（Microsoft Store）のタイルとロゴ（AppxManifest.xml が使う）
// - packaging/icons/nucleus.ico     … Windows の実行ファイルのアイコン（ImageMagick の convert が要る）
// - packaging/icons/png/*.png       … Linux・macOS などに使う正方形のロゴ
// - docs/store/images/*.png         … Store の画面に出すロゴ（300×300・1080×1080）
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');
const { chromium } = require('playwright');

const root = path.resolve(__dirname, '..');
const logo = fs.readFileSync(path.join(root, 'packaging/icons/logo.svg'), 'utf8');
const assets = path.join(root, 'packaging/windows/Assets');
const pngs = path.join(root, 'packaging/icons/png');
const store = path.join(root, 'docs/store/images');

// [ファイル, 幅, 高さ, ロゴの大きさ（短い辺に対する割合）]
const jobs = [];
const scaled = (name, w, h, frac, scales = [100, 125, 150, 200, 400]) => {
  for (const s of scales) {
    jobs.push([path.join(assets, `${name}.scale-${s}.png`), Math.round((w * s) / 100), Math.round((h * s) / 100), frac]);
  }
};
// タスクバー・スタートの一覧（44×44）。targetsize はエクスプローラーやタスクバーが使う。
scaled('Square44x44Logo', 44, 44, 1);
for (const t of [16, 24, 32, 48, 256]) {
  jobs.push([path.join(assets, `Square44x44Logo.targetsize-${t}.png`), t, t, 1]);
  jobs.push([path.join(assets, `Square44x44Logo.targetsize-${t}_altform-unplated.png`), t, t, 1]);
  jobs.push([path.join(assets, `Square44x44Logo.altform-lightunplated_targetsize-${t}.png`), t, t, 1]);
}
scaled('Square71x71Logo', 71, 71, 0.8);
scaled('Square150x150Logo', 150, 150, 0.6);
scaled('Wide310x150Logo', 310, 150, 0.6);
scaled('Square310x310Logo', 310, 310, 0.6);
scaled('StoreLogo', 50, 50, 1);
scaled('SplashScreen', 620, 300, 0.5);
for (const s of [16, 24, 32, 48, 64, 128, 256, 512, 1024]) jobs.push([path.join(pngs, `${s}.png`), s, s, 1]);
jobs.push([path.join(store, 'logo-300.png'), 300, 300, 1]);
jobs.push([path.join(store, 'logo-1080.png'), 1080, 1080, 1]);

(async () => {
  for (const d of [assets, pngs, store]) fs.mkdirSync(d, { recursive: true });
  const browser = await chromium.launch();
  const page = await browser.newPage();
  for (const [file, w, h, frac] of jobs) {
    const size = Math.floor(Math.min(w, h) * frac);
    await page.setViewportSize({ width: w, height: h });
    await page.setContent(
      `<html><body style="margin:0;background:transparent;width:${w}px;height:${h}px;display:flex;align-items:center;justify-content:center">` +
        logo.replace('<svg ', `<svg width="${size}" height="${size}" `) +
        '</body></html>',
    );
    await page.screenshot({ path: file, omitBackground: true });
  }
  await browser.close();
  const ico = [16, 24, 32, 48, 64, 128, 256].map((s) => path.join(pngs, `${s}.png`));
  execFileSync('convert', [...ico, path.join(root, 'packaging/icons/nucleus.ico')]);
  console.log(`${jobs.length} 枚の PNG と nucleus.ico を作った`);
})();
