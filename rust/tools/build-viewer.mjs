import { build } from 'esbuild'
import { readFile, writeFile } from 'node:fs/promises'

const { outputFiles } = await build({
  entryPoints: ['viewer.js'], bundle: true, write: false,
  format: 'iife', minify: true, target: 'es2020'
})
const template = await readFile('viewer.html.in', 'utf8')
const license = await readFile('node_modules/three/LICENSE', 'utf8')
await writeFile('../viewer.html', template
  .replace('%%LICENSE%%', () => license)
  .replace('%%BUNDLE%%', () => outputFiles[0].text))
