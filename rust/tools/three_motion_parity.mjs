// Independent playback of a serialized GLB with Three.js, compared with the
// engine's samples of the same file (`motion samples GLB --out SAMPLES`).
//
//   node rust/tools/three_motion_parity.mjs THREE_DIR GLB SAMPLES.json OUT.json [TOLERANCE_M]
//
// THREE_DIR holds node_modules/three: rust/tools pins it (npm ci --prefix rust/tools). The loader reads the
// file as an engine would: GLTFLoader for nodes, skins and animations, an
// AnimationMixer for each clip and SkinnedMesh.applyBoneTransform for vertex
// positions. Texture images are not decoded (Node has no image decoder); they
// do not affect positions.
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { join } from 'node:path';

const [threeDir, glbPath, samplesPath, outPath, tolArg] = process.argv.slice(2);
if (!outPath) {
  console.error('usage: three_motion_parity.mjs THREE_DIR GLB SAMPLES.json OUT.json [TOLERANCE_M]');
  process.exit(2);
}
const tolerance = tolArg ? Number(tolArg) : 1e-4;
const root = join(threeDir, 'node_modules', 'three');
const THREE = await import(pathToFileURL(join(root, 'build', 'three.module.js')).href);
const { GLTFLoader } = await import(pathToFileURL(join(root, 'examples', 'jsm', 'loaders', 'GLTFLoader.js')).href);

const bytes = readFileSync(glbPath);
const buffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
const samples = JSON.parse(readFileSync(samplesPath, 'utf8'));

const loader = new GLTFLoader();
loader.register((parser) => {
  parser.loadTexture = () => Promise.resolve(null);
  return { name: 'positions_only' };
});
const gltf = await new Promise((resolve, reject) => loader.parse(buffer, '', resolve, reject));
const scene = gltf.scene;

// Each LOD's skinned meshes, in primitive order.
const lods = [];
for (const lod of samples.lods) {
  const object = await gltf.parser.getDependency('node', lod.node);
  const meshes = [];
  if (object.isMesh) meshes.push(object);
  else object.children.filter((c) => c.isMesh).forEach((c) => meshes.push(c));
  lods.push(meshes);
}
const markers = samples.markers.map((name) => scene.getObjectByName(THREE.PropertyBinding.sanitizeNodeName(name)) || scene.getObjectByName(name));

const v = new THREE.Vector3();
function positions(meshes, every) {
  const out = [];
  let index = 0;
  for (const mesh of meshes) {
    const count = mesh.geometry.attributes.position.count;
    for (let i = 0; i < count; i++, index++) {
      if (index % every !== 0) continue;
      mesh.getVertexPosition(i, v); // morphs and skinning, mesh space
      v.applyMatrix4(mesh.matrixWorld);
      out.push(v.x, v.y, v.z);
    }
  }
  return out;
}

const mixer = new THREE.AnimationMixer(scene);
const report = { glb: glbPath, three: THREE.REVISION, tolerance, units: 'm', clips: [], pass: true };
for (const clip of samples.clips) {
  const animation = gltf.animations.find((a) => a.name === clip.name);
  const entry = { name: clip.name, rootMotion: clip.rootMotion, loop: clip.loop, duration: clip.duration,
    threeDuration: animation ? animation.duration : null, byKind: {}, maxError: 0, worst: null, frames: clip.frames.length };
  if (!animation) {
    entry.error = 'missing animation';
    report.pass = false;
    report.clips.push(entry);
    continue;
  }
  mixer.stopAllAction();
  const action = mixer.clipAction(animation);
  action.setLoop(THREE.LoopOnce, 1);
  action.clampWhenFinished = true;
  action.reset().play();
  const wrap = {};
  for (const frame of clip.frames) {
    // A LoopOnce action pauses at its end; start each sample from a fresh action.
    action.reset().play();
    mixer.setTime(frame.t);
    scene.updateMatrixWorld(true);
    let worst = 0;
    let where = null;
    frame.lods.forEach((engine, l) => {
      const three = positions(lods[l], samples.every);
      if (three.length !== engine.length) {
        entry.error = `LOD ${l}: ${three.length / 3} sampled vertices, engine ${engine.length / 3}`;
        worst = Infinity;
        return;
      }
      for (let i = 0; i < engine.length; i += 3) {
        const d = Math.hypot(three[i] - engine[i], three[i + 1] - engine[i + 1], three[i + 2] - engine[i + 2]);
        if (d > worst) { worst = d; where = { lod: l, vertex: (i / 3) * samples.every }; }
      }
      if (frame.kind === 'wrap') (wrap[l] ||= []).push(three);
    });
    frame.markers.forEach((p, k) => {
      const o = markers[k];
      if (!o) return;
      o.getWorldPosition(v);
      const d = Math.hypot(v.x - p[0], v.y - p[1], v.z - p[2]);
      if (d > worst) { worst = d; where = { marker: samples.markers[k] }; }
    });
    const k = (entry.byKind[frame.kind] ||= { samples: 0, maxError: 0 });
    k.samples += 1;
    k.maxError = Math.max(k.maxError, worst);
    if (worst > entry.maxError) { entry.maxError = worst; entry.worst = { t: frame.t, kind: frame.kind, ...where }; }
  }
  // Loop seam as Three.js plays it: the last frame against the first, per
  // LOD. A root-motion clip travels between them, so its uniform offset is
  // removed first and reported as rootTravel.
  if (clip.loop) {
    const seam = (a, b) => {
      const n = a.length / 3;
      const mean = [0, 1, 2].map((c) => (clip.rootMotion ? a.reduce((s, x, i) => (i % 3 === c ? s + (b[i] - x) : s), 0) / n : 0));
      let m = 0;
      for (let i = 0; i < a.length; i += 3) m = Math.max(m, Math.hypot(b[i] - a[i] - mean[0], b[i + 1] - a[i + 1] - mean[1], b[i + 2] - a[i + 2] - mean[2]));
      return { seam: m, travel: Math.hypot(...mean) };
    };
    const pairs = Object.values(wrap).map((pair) => (pair.length === 2 ? seam(pair[0], pair[1]) : null));
    entry.loopSeam = pairs.map((p) => p && p.seam);
    if (clip.rootMotion) entry.rootTravel = pairs.map((p) => p && p.travel);
  }
  entry.pass = !entry.error && entry.maxError <= tolerance;
  report.pass &&= entry.pass;
  report.clips.push(entry);
}
writeFileSync(outPath, JSON.stringify(report, null, 2));
console.log(JSON.stringify({ pass: report.pass, clips: report.clips.map((c) => [c.name, c.maxError, c.pass]) }));
process.exit(report.pass ? 0 : 1);
