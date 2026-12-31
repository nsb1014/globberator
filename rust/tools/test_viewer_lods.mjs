import { test } from 'node:test'
import assert from 'node:assert/strict'
import { addNativeLodRoots } from './viewer_lods.js'

function native() {
  return {
    asset: { generator: 'globberator' }, extensionsUsed: ['MSFT_lod'], scene: 0,
    scenes: [{ nodes: [0, 2, 4] }], meshes: [{},{},{},{}], skins: [{ joints: [0,1] }],
    nodes: [
      { name: 'root', children: [1] }, { name: 'joint' },
      { name: 'body_LOD0', mesh: 0, skin: 0, extensions: { MSFT_lod: { ids: [3] } } },
      { name: 'body_LOD1', mesh: 1, skin: 0 },
      { name: 'shell_LOD0', mesh: 2, skin: 0, extensions: { MSFT_lod: { ids: [5] } } },
      { name: 'shell_LOD2', mesh: 3, skin: 0 }, { name: 'unrelated', mesh: 0, skin: 0 },
    ],
  }
}

test('only explicitly linked roots are loaded for the bundled viewer', () => {
  const doc = native(), before = structuredClone(doc)
  addNativeLodRoots(doc)
  assert.deepEqual(doc.scenes[0].nodes, [0,2,4,3,5])
  doc.scenes[0].nodes = before.scenes[0].nodes
  assert.deepEqual(doc, before, 'nothing except loader scene membership changes')
})
test('all-in-scene legacy and foreign optional extensions retain their existing scene', () => {
  for (const foreign of [false, true]) {
    const doc = native()
    if (foreign) doc.asset.generator = 'foreign'
    else {
      delete doc.extensionsUsed
      doc.scenes[0].nodes = [0,2,3,4,5]
    }
    const before = structuredClone(doc)
    addNativeLodRoots(doc)
    assert.deepEqual(doc, before)
  }
})
test('duplicate, existing root, self, child, missing, different-skin and unrelated-family alternates are refused', () => {
  for (const fix of [
    d => { d.nodes[2].extensions.MSFT_lod.ids = [3,3] },
    d => { d.nodes[2].extensions.MSFT_lod.ids = [4] },
    d => { d.nodes[2].extensions.MSFT_lod.ids = [2] },
    d => { d.nodes[0].children.push(3) },
    d => { d.nodes[3].children = [3] },
    d => { d.nodes[2].extensions.MSFT_lod.ids = [90] },
    d => { d.nodes[3].skin = 1 },
    d => { d.nodes[2].extensions.MSFT_lod.ids = [6] },
  ]) {
    const doc = native()
    fix(doc)
    const roots = [...doc.scenes[0].nodes]
    assert.throws(() => addNativeLodRoots(doc), /MSFT_lod/)
    assert.deepEqual(doc.scenes[0].nodes, roots, 'no partial scene change')
  }
})
