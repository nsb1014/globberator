import * as T from 'three'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import { addNativeLodRoots } from './viewer_lods.js'

const $ = id => document.getElementById(id)
const main = document.querySelector('main')
const footer = document.querySelector('footer')
const canvas = document.createElement('canvas')
document.body.append(canvas)
let dispose = () => {}, generation = 0

function message(text) {
  main.hidden = false
  canvas.hidden = footer.hidden = true
  $('message').textContent = text
}

function decode(encoded) {
  const size = encoded.length / 4 * 3 - (encoded.endsWith('==') ? 2 : encoded.endsWith('=') ? 1 : 0)
  const bytes = new Uint8Array(size)
  for (let i = 0, k = 0; i < encoded.length; i += 65536) {
    const part = atob(encoded.slice(i, i + 65536))
    for (let j = 0; j < part.length; j++) bytes[k++] = part.charCodeAt(j)
  }
  return bytes.buffer
}

function release(root) {
  root.traverse(node => {
    node.geometry?.dispose()
    node.skeleton?.dispose()
    for (const material of [].concat(node.material || [])) {
      for (const item of Object.values(material)) {
        if (item?.isTexture) {
          item.image?.close?.()
          item.dispose()
        }
      }
      material.dispose()
    }
  })
}

function display(renderer, gltf) {
  const model = gltf.scene
  const meshes = [], levels = new Map()
  model.traverse(node => {
    if (node.isMesh) {
      node.frustumCulled = false
      meshes.push(node)
    }
    const match = node.name.match(/_LOD(\d+)$/i)
    if (match) {
      const level = Number(match[1])
      if (!levels.has(level)) levels.set(level, [])
      levels.get(level).push(node)
    }
  })
  if (!meshes.length) throw Error('No visible meshes in the default scene.')
  const scene = new T.Scene()
  scene.add(model, new T.HemisphereLight(0xe8f2ff, 0x9e94b1, 1.7))
  function light(color, intensity, x, y, z) {
    const sun = new T.DirectionalLight(color, intensity)
    sun.position.set(x, y, z)
    scene.add(sun)
  }
  light(0xfff4ea, 2.1, -.6, 1, .8)
  light(0x85eaff, 2.5, .1, .5, -.9)
  light(0xcabaff, 1, .9, .1, .2)
  const camera = new T.PerspectiveCamera(34, 1, .01, 100)
  const controls = new OrbitControls(camera, canvas)
  const mixer = new T.AnimationMixer(model)
  const helper = new T.SkeletonHelper(model)
  scene.add(helper)
  const clock = new T.Clock()
  dispose = () => {
    renderer.setAnimationLoop(null)
    window.onresize = null
    mixer.stopAllAction()
    controls.dispose()
    release(scene)
  }
  const bounds = new T.Box3().setFromObject(model, true)
  const center = bounds.getCenter(new T.Vector3())
  const radius = bounds.getSize(new T.Vector3()).length() * .5
  if (!Number.isFinite(radius) || radius <= 0) throw Error('Invalid mesh bounds.')
  camera.near = radius / 1000
  camera.far = radius * 200
  controls.minDistance = radius / 10
  controls.maxDistance = radius * 40
  controls.enableDamping = true
  function fit() {
    renderer.setSize(innerWidth, innerHeight)
    camera.aspect = innerWidth / innerHeight
    camera.updateProjectionMatrix()
    controls.target.copy(center)
    const distance = radius * 4.35 / Math.min(1, camera.aspect)
    camera.position.copy(center).addScaledVector(new T.Vector3(.78, .22, .68).normalize(), distance)
    controls.update()
  }
  $('reset').onclick = window.onresize = fit
  fit()

  const lod = $('lod')
  lod.replaceChildren()
  for (const level of [...levels.keys()].sort((a,b) => a-b)) lod.add(new Option('LOD ' + level, level))
  lod.hidden = levels.size < 2
  lod.onchange = () => {
    for (const [level, nodes] of levels) for (const node of nodes) node.visible = level === Number(lod.value)
  }
  lod.onchange()
  function toggle(id, update) {
    const btn = $(id)
    function set(value) {
      btn.setAttribute('aria-pressed', String(value))
      update(value)
    }
    set(false)
    btn.onclick = () => set(btn.getAttribute('aria-pressed') !== 'true')
  }
  toggle('wire', value => {
    for (const mesh of meshes) for (const mat of [].concat(mesh.material)) mat.wireframe = value
  })
  $('bones').hidden = !helper.bones.length
  toggle('bones', value => { helper.visible = value })
  const clips = $('clips'), play = $('play')
  clips.replaceChildren()
  gltf.animations.forEach((clip, i) => clips.add(new Option(clip.name || 'Clip ' + (i+1), i)))
  clips.hidden = play.hidden = !gltf.animations.length
  let playing = true
  play.textContent = 'Pause'
  play.onclick = () => {
    playing = !playing
    play.textContent = playing ? 'Pause' : 'Play'
  }
  clips.onchange = () => {
    mixer.stopAllAction()
    mixer.clipAction(gltf.animations[clips.selectedIndex]).reset().play()
    mixer.update(0)
  }
  if (gltf.animations.length) clips.onchange()
  renderer.render(scene, camera)
  main.hidden = true
  canvas.hidden = footer.hidden = false
  renderer.setAnimationLoop(() => {
    const dt = clock.getDelta()
    if (playing) mixer.update(Math.min(dt, .1))
    controls.update()
    renderer.render(scene, camera)
  })
}

function start() {
  const context = canvas.getContext('webgl2', {antialias:true, alpha:true})
  if (!context) return message('WebGL 2 is unavailable. Enable hardware acceleration or try another browser.')
  const renderer = new T.WebGLRenderer({canvas, context, alpha:true, antialias:true})
  renderer.setPixelRatio(Math.min(devicePixelRatio, 1.75))
  canvas.addEventListener('webglcontextlost', () => message('Graphics connection lost. Reload this page.'))
  async function load(read) {
    const id = ++generation
    dispose()
    message('Loading model…')
    const timer = setTimeout(() => {
      if (id === generation) message('Still loading. Check that the GLB contains its textures or open another file.')
    }, 20000)
    try {
      const bytes = await read()
      if (new DataView(bytes).getUint32(0, true) !== 0x46546c67) throw Error('Choose a binary GLB file.')
      const manager = new T.LoadingManager()
      manager.setURLModifier(url => {
        if (!/^(data|blob):/.test(url)) throw Error('External resources are disabled. Embed all textures and buffers.')
        return url
      })
      const loader = new GLTFLoader(manager)
      loader.register(parser => ({
        name: 'GlobberatorNativeLods',
        beforeRoot() { addNativeLodRoots(parser.json) }
      }))
      const gltf = await loader.parseAsync(bytes, '')
      if (id !== generation) return release(gltf.scene)
      display(renderer, gltf)
    } catch (err) {
      if (id === generation) message('Cannot display this GLB. ' + err.message.slice(0, 140))
    } finally {
      clearTimeout(timer)
    }
  }
  $('open').hidden = false
  $('open').onclick = () => $('file').click()
  $('file').onchange = () => {
    const file = $('file').files[0]
    if (file) load(() => file.arrayBuffer())
    $('file').value = ''
  }
  const asset = $('asset').textContent.trim()
  if (asset) load(() => decode(asset))
  else message('Choose a self-contained GLB with Open GLB. Your file stays on this device.')
}
try { start() } catch (error) { message('Could not start the viewer. ' + error.message.slice(0, 140)) }
