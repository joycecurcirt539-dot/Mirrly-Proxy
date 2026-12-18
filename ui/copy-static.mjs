import fs from 'node:fs';
import path from 'node:path';

const uiRoot = import.meta.dirname;
const repoRoot = path.resolve(uiRoot, '..');
const distDir = path.join(uiRoot, 'dist');
const distAssets = path.join(distDir, 'assets');
const distWallpapers = path.join(distAssets, 'wallpapers');

fs.mkdirSync(distWallpapers, { recursive: true });
fs.copyFileSync(path.join(uiRoot, 'src', 'index.html'), path.join(distDir, 'index.html'));
fs.copyFileSync(path.join(uiRoot, 'src', 'styles.css'), path.join(distDir, 'styles.css'));

const avSrc = path.join(repoRoot, 'assets', 'avatar_developer.png');
if (fs.existsSync(avSrc)) {
  fs.copyFileSync(avSrc, path.join(distAssets, 'avatar_developer.png'));
}
const iconSrc = path.join(repoRoot, 'assets', 'icons', '128x128.png');
if (fs.existsSync(iconSrc)) {
  fs.copyFileSync(iconSrc, path.join(distAssets, 'mirrly_icon.png'));
}

const wpSrcDir = path.join(repoRoot, 'assets', 'wallpapers');
for (const file of fs.readdirSync(wpSrcDir)) {
  fs.copyFileSync(path.join(wpSrcDir, file), path.join(distWallpapers, file));
}
console.log('Copied UI static assets into ui/dist');
