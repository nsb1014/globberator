// Independent playback of a serialized GLB with Three.js, compared with the
// engine's samples of the same file (`motion samples GLB --out SAMPLES`).
//
//   node rust/tools/three_motion_parity.mjs THREE_DIR GLB SAMPLES.json OUT.json [TOLERANCE_M]
//
// THREE_DIR holds node_modules/three: rust/tools pins it (npm ci --prefix rust/tools). The loader reads the
// file as an engine would: GLTFLoader for nodes, skins and animations, an
// AnimationMixer for each clip and SkinnedMesh.applyBoneTransform for vertex
// positions. Each sample is checked from a fresh clamped action (endpoint
// parity), then each loop is played continuously through one real repeat. Texture images are not decoded (Node has no image decoder); they
// do not affect positions.
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { join } from 'node:path';
import { addNativeLodRoots } from './viewer_lods.js';

const [threeDir, glbPath, samplesPath, outPath, tolArg] = process.argv.slice(2);
if (!outPath) {
  console.error('usage: three_motion_parity.mjs THREE_DIR GLB SAMPLES.json OUT.json [TOLERANCE_M]');
  process.exit(2);
}
const tolerance = tolArg ? Number(tolArg) : 1e-4;
// A declared loop must close to this, per vertex, after the cycle delta.
const seamTolerance = 1e-4;
const root = join(threeDir, 'node_modules', 'three');
const THREE = await import(pathToFileURL(join(root, 'build', 'three.module.js')).href);
const { GLTFLoader } = await import(pathToFileURL(join(root, 'examples', 'jsm', 'loaders', 'GLTFLoader.js')).href);

const bytes = readFileSync(glbPath);
const buffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
const samples = JSON.parse(readFileSync(samplesPath, 'utf8'));

const loader = new GLTFLoader();
loader.register((parser) => {
  parser.loadTexture = () => Promise.resolve(null);
  // This harness intentionally samples every native LOD. Attach declared
  // alternatives in memory before animation binding, as the viewer does.
  return { name: 'positions_only', beforeRoot() { addNativeLodRoots(parser.json); } };
});
const gltf = await new Promise((resolve, reject) => loader.parse(buffer, '', resolve, reject));
const scene = gltf.scene;

// Each LOD's skinned meshes, in primitive order.
const lods = [];
for (const lod of samples.lods) {
  const object = await gltf.parser.getDependency('node', lod.node);
  let parent = object;
  while (parent && parent !== scene) parent = parent.parent;
  if (parent !== scene) throw new Error('sampled LOD node ' + lod.node + ' is outside playback scene');
  const meshes = [];
  if (object.isMesh) meshes.push(object);
  else object.children.filter((c) => c.isMesh).forEach((c) => meshes.push(c));
  lods.push(meshes);
}
const rootName = THREE.PropertyBinding.sanitizeNodeName('root');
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
const report = { glb: glbPath, three: THREE.REVISION, tolerance, seamTolerance, units: 'm', clips: [], pass: true };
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
  // Loop seam. The cycle delta is the root translation track's last key
  // minus its first, as the file declares it (zero for an in-place clip). A
  // root-motion consumer adds it once per repeat, so the clip is continuous
  // when every vertex at the end equals the start plus that delta. Bones
  // that also carried the travel would leave a second delta at the seam.
  if (clip.loop) {
    const rootTrack = animation.tracks.find((t) => t.name === `${rootName}.position`);
    const delta = rootTrack ? [0, 1, 2].map((c) => rootTrack.values[rootTrack.values.length - 3 + c] - rootTrack.values[c]) : [0, 0, 0];
    entry.cycleDelta = { source: rootTrack ? 'root translation track' : 'no root translation track', value: delta, length: Math.hypot(...delta) };
    const seam = (a, b) => {
      let m = 0;
      let mean = [0, 0, 0];
      for (let i = 0; i < a.length; i += 3) {
        const d = [b[i] - a[i], b[i + 1] - a[i + 1], b[i + 2] - a[i + 2]];
        m = Math.max(m, Math.hypot(d[0] - delta[0], d[1] - delta[1], d[2] - delta[2]));
        mean = mean.map((x, c) => x + d[c] / (a.length / 3));
      }
      return { seam: m, travel: Math.hypot(...mean) };
    };
    const pairs = lods.map((_, l) => (wrap[l] && wrap[l].length === 2 ? seam(wrap[l][0], wrap[l][1]) : null));
    entry.loopSeam = pairs.map((p) => p && p.seam);
    entry.seamTravel = pairs.map((p) => p && p.travel);
    // Continuous playback through one real repeat: a looping action advanced
    // in small steps from 0, sampled on both sides of the seam and compared
    // with the engine's samples of the first cycle at the same clip time.
    const inner = clip.frames.filter((f) => f.kind === 'midpoint');
    const before = inner.length ? inner[inner.length - 1] : null;
    const after = inner.length ? inner[0] : null;
    const repeat = { samples: [], maxError: 0 };
    if (before && after) {
      mixer.stopAllAction();
      const looping = mixer.clipAction(animation);
      looping.setLoop(THREE.LoopRepeat, Infinity);
      looping.clampWhenFinished = false;
      looping.reset().play();
      mixer.setTime(0);
      let now = 0;
      const step = Math.min(1 / 60, clip.duration / 16);
      const advance = (to) => {
        while (to - now > 1e-12) {
          const dt = Math.min(step, to - now);
          mixer.update(dt);
          now += dt;
        }
        scene.updateMatrixWorld(true);
      };
      for (const [frame, at, side] of [[before, before.t, 'before seam'], [after, clip.duration + after.t, 'after seam'],
        [before, 2 * clip.duration + before.t - clip.duration, 'before second seam']]) {
        advance(at);
        let worst = 0;
        frame.lods.forEach((engine, l) => {
          const three = positions(lods[l], samples.every);
          for (let i = 0; i < engine.length; i += 3) worst = Math.max(worst, Math.hypot(three[i] - engine[i], three[i + 1] - engine[i + 1], three[i + 2] - engine[i + 2]));
        });
        repeat.samples.push({ side, playedTime: at, clipTime: frame.t, maxError: worst });
        repeat.maxError = Math.max(repeat.maxError, worst);
      }
      mixer.stopAllAction();
    } else {
      repeat.error = 'no samples on both sides of the seam';
    }
    entry.repeat = repeat;
    const seamOk = pairs.length > 0 && pairs.every((p) => p && p.seam <= seamTolerance);
    if (!seamOk) entry.error = entry.error || `declared loop: seam ${JSON.stringify(entry.loopSeam)} m exceeds ${seamTolerance} m or is missing`;
    if (repeat.error || repeat.maxError > tolerance) entry.error = entry.error || `continuous repeat: ${repeat.error || `${repeat.maxError} m from the engine's first cycle`}`;
  }
  entry.pass = !entry.error && entry.maxError <= tolerance;
  report.pass &&= entry.pass;
  report.clips.push(entry);
}
writeFileSync(outPath, JSON.stringify(report, null, 2));
console.log(JSON.stringify({ pass: report.pass, clips: report.clips.map((c) => [c.name, c.maxError, c.pass, c.error || null]) }));
process.exit(report.pass ? 0 : 1);
