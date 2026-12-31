// The bundled viewer switches native detail levels by name. Load their
// declared alternate mesh roots into the loader's private scene, never into
// the delivered GLB. An ordinary GLTFLoader sees only the finest level.
export function addNativeLodRoots(doc) {
  if (doc.asset?.generator !== 'globberator' || !doc.extensionsUsed?.includes('MSFT_lod')) return
  const nodes = doc.nodes, scene = doc.scenes?.[doc.scene ?? 0], roots = scene?.nodes
  const fail = () => { throw Error('Invalid native MSFT_lod scene roots.') }
  if (!Array.isArray(nodes) || !Array.isArray(roots)) fail()
  const valid = i => Number.isSafeInteger(i) && i >= 0 && i < nodes.length
  const parents = new Set(), seen = new Set(roots), lower = []
  if (seen.size !== roots.length || roots.some(i => !valid(i))) fail()
  for (const n of nodes) for (const c of n.children || []) {
    if (!valid(c) || parents.has(c)) fail()
    parents.add(c)
  }
  const meshRoot = i => valid(i) && !parents.has(i) && !nodes[i].children?.length &&
    Number.isSafeInteger(nodes[i].mesh) && nodes[i].mesh >= 0 && nodes[i].mesh < (doc.meshes?.length || 0)
  const level = i => /^(.*)_LOD(\d+)$/i.exec(nodes[i].name || '')
  for (const high of roots) {
    const extension = nodes[high].extensions?.MSFT_lod
    if (!extension) continue
    if (!meshRoot(high) || !Array.isArray(extension.ids) || !extension.ids.length) fail()
    const name = level(high)
    if (!name) fail()
    let previous = Number(name[2])
    for (const i of extension.ids) {
      if (!meshRoot(i) || seen.has(i) || nodes[i].skin !== nodes[high].skin ||
          nodes[i].extensions?.MSFT_lod) fail()
      const next = level(i)
      if (!next || next[1] !== name[1] || !(Number(next[2]) > previous)) fail()
      previous = Number(next[2])
      seen.add(i)
      lower.push(i)
    }
  }
  // Leave old all-in-scene files unchanged; only add explicit alternatives
  // of the selected scene. GLTFLoader still owns skin/animation loading.
  scene.nodes = roots.concat(lower)
}
