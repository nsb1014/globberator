// Compare engine samples from the three_playback Cargo example to the exact
// exported GLB. No browser, renderer, WebGL context, or texture decoding.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createInterface } from 'node:readline';
import { AnimationMixer, LoopOnce, Texture, Vector3 } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { addNativeLodRoots } from './viewer_lods.js';

const file = process.argv[2];
const bytes = await readFile(file);
const loader = new GLTFLoader();
// Only substitute images. Keep the GLB nodes, accessors, inverse bind
// matrices, skin normalization and animation tracks on the real loader path.
loader.register(parser => ({
  name: 'SkipTextureDecoding',
  beforeRoot() { addNativeLodRoots(parser.json); },
  loadTexture: async () => new Texture(),
}));
const { scene, animations, parser } = await loader.parseAsync(
  bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength), '',
);
const meshes = new Map();
scene.traverse(object => {
  if (object.isSkinnedMesh) meshes.set(parser.associations.get(object).nodes, object);
});
assert(meshes.size && animations.length, 'expected skinned meshes and animation');
const clips = new Map(animations.map(clip => [clip.name, clip]));
assert.equal(clips.size, animations.length, 'duplicate clip names');
const mixer = new AnimationMixer(scene);
const point = new Vector3();
const toleranceM = 1e-4;
let maxErrorM = 0;
let samples = 0;
let current;
const checked = new Set();

function compare(expected, label) {
  assert(expected.every(Number.isFinite), 'non-finite reference ' + label);
  const error = Math.hypot(point.x - expected[0], point.y - expected[1], point.z - expected[2]);
  assert(error <= toleranceM, file + ' ' + label + ': ' + error + ' m exceeds ' + toleranceM + ' m');
  maxErrorM = Math.max(maxErrorM, error);
}

for await (const line of createInterface({ input: process.stdin })) {
  const { clip, time, bones, lods } = JSON.parse(line);
  const track = clips.get(clip);
  assert(track, 'missing clip ' + clip);
  if (current !== clip) {
    mixer.stopAllAction();
    const action = mixer.clipAction(track).reset().setLoop(LoopOnce, 1);
    action.clampWhenFinished = true; // sample the final key, not the first
    action.play();
    current = clip;
    checked.add(clip);
  }
  mixer.setTime(time);
  scene.updateMatrixWorld(true);
  assert.equal(lods.length, meshes.size);
  for (const { node, count, vertices } of lods) {
    const mesh = meshes.get(node);
    assert(mesh, 'missing skinned mesh on node ' + node);
    const where = clip + ' at ' + time + ' s, ' + mesh.name;
    assert.equal(mesh.geometry.attributes.position.count, count, where);
    assert.equal(mesh.skeleton.bones.length, bones.length, where);
    mesh.skeleton.bones.forEach((bone, i) => {
      point.setFromMatrixPosition(bone.matrixWorld);
      compare(bones[i], where + ' joint ' + bone.name);
    });
    for (const [index, position] of vertices) {
      mesh.getVertexPosition(index, point).applyMatrix4(mesh.matrixWorld);
      compare(position, where + ' vertex ' + index);
    }
  }
  samples++;
}
assert.equal(checked.size, clips.size, 'not all clips exercised');
console.log(JSON.stringify({ file, clips: [...checked], lods: meshes.size, samples, maxErrorM, toleranceM }));
