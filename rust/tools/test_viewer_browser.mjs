// Zero-dependency headless Chrome CDP check for viewer.html and embedded previews.
// Usage: node rust/tools/test_viewer_browser.mjs VIEWER.html SINGLE_LOD.html MULTI_LOD.html
import { spawn } from 'node:child_process'
import { pathToFileURL } from 'node:url'
import http from 'node:http'

const [viewerPath, singlePath, multiPath] = process.argv.slice(2)
if (!viewerPath || !singlePath || !multiPath) {
  console.error('usage: node test_viewer_browser.mjs VIEWER.html SINGLE_LOD.html MULTI_LOD.html')
  process.exit(2)
}

const chromeBin = process.env.CHROME_BIN || '/usr/local/bin/google-chrome'
const port = 9330 + (process.pid % 400)
const chrome = spawn(chromeBin, [
  '--headless=new',
  '--no-sandbox',
  '--disable-gpu-sandbox',
  '--use-gl=angle',
  '--use-angle=swiftshader',
  '--enable-unsafe-swiftshader',
  '--ignore-gpu-blocklist',
  `--remote-debugging-port=${port}`,
  'about:blank',
], { stdio: ['ignore', 'ignore', 'pipe'] })

const sleep = ms => new Promise(r => setTimeout(r, ms))

async function getTargets() {
  for (let i = 0; i < 60; i++) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`)
      if (res.ok) {
        const list = await res.json()
        const page = list.find(t => t.type === 'page' && t.webSocketDebuggerUrl)
        if (page) return page
      }
    } catch {}
    await sleep(150)
  }
  throw new Error('Timed out waiting for headless Chrome DevTools endpoint')
}

async function connect(wsUrl) {
  const ws = new WebSocket(wsUrl)
  await new Promise((resolve, reject) => {
    ws.addEventListener('open', resolve, { once: true })
    ws.addEventListener('error', reject, { once: true })
  })
  let seq = 0
  const pending = new Map()
  const errors = []
  ws.addEventListener('message', ev => {
    const msg = JSON.parse(ev.data)
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id)
      pending.delete(msg.id)
      if (msg.error) reject(new Error(msg.error.message))
      else resolve(msg.result)
    } else if (msg.method === 'Runtime.exceptionThrown') {
      errors.push(msg.params?.exceptionDetails?.text || 'Runtime exception')
    }
  })
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++seq
    pending.set(id, { resolve, reject })
    ws.send(JSON.stringify({ id, method, params }))
  })
  await send('Page.enable')
  await send('Runtime.enable')
  return { ws, send, errors }
}

async function evalJs(send, expression) {
  const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.text)
  return r.result.value
}

async function waitFor(send, expr, timeoutMs = 15000) {
  const start = Date.now()
  while (Date.now() - start < timeoutMs) {
    const val = await evalJs(send, expr)
    if (val) return val
    await sleep(150)
  }
  throw new Error(`Timed out waiting for: ${expr}`)
}

const results = {}
try {
  const page = await getTargets()
  const { ws, send, errors } = await connect(page.webSocketDebuggerUrl)

  // 1. Standalone empty viewer.html
  await send('Page.navigate', { url: pathToFileURL(viewerPath).href })
  const empty = await waitFor(send, `(() => {
    const m = document.querySelector('#message')?.textContent?.trim() || '';
    if (!m || m.startsWith('Open this file')) return null;
    return {
      message: m,
      mainHidden: document.querySelector('main').hidden,
      footerHidden: document.querySelector('footer').hidden,
      openHidden: document.querySelector('#open').hidden,
    };
  })()`)
  if (empty.mainHidden || !empty.footerHidden || empty.openHidden || !empty.message.includes('Open GLB')) {
    throw new Error(`Unexpected empty viewer state: ${JSON.stringify(empty)}`)
  }
  results.emptyViewer = empty

  // 2. Single-LOD embedded preview HTML
  await send('Page.navigate', { url: pathToFileURL(singlePath).href })
  const single = await waitFor(send, `(() => {
    const footer = document.querySelector('footer');
    if (!footer || footer.hidden) return null;
    const lod = document.querySelector('#lod');
    const clips = document.querySelector('#clips');
    return {
      mainHidden: document.querySelector('main').hidden,
      footerHidden: footer.hidden,
      lodHidden: lod.hidden,
      lodCount: lod.options.length,
      clips: [...clips.options].map(o => o.text),
    };
  })()`)
  if (!single.mainHidden || single.footerHidden || !single.lodHidden || single.clips.length === 0) {
    throw new Error(`Unexpected single-LOD viewer state: ${JSON.stringify(single)}`)
  }
  results.singleLod = single

  // 3. Multi-LOD embedded preview HTML + LOD switch
  await send('Page.navigate', { url: pathToFileURL(multiPath).href })
  const multi = await waitFor(send, `(() => {
    const footer = document.querySelector('footer');
    if (!footer || footer.hidden) return null;
    const lod = document.querySelector('#lod');
    if (lod.options.length < 2) return null;
    const switched = [];
    for (let i = 0; i < lod.options.length; i++) {
      lod.selectedIndex = i;
      lod.onchange();
      switched.push(lod.options[i].text);
    }
    return {
      mainHidden: document.querySelector('main').hidden,
      footerHidden: footer.hidden,
      lodHidden: lod.hidden,
      lods: switched,
      clips: [...document.querySelector('#clips').options].map(o => o.text),
    };
  })()`)
  if (!multi.mainHidden || multi.footerHidden || multi.lodHidden || multi.lods.length < 3) {
    throw new Error(`Unexpected multi-LOD viewer state: ${JSON.stringify(multi)}`)
  }
  results.multiLod = multi

  // 4. Missing WebGL 2 fallback message
  const script = await send('Page.addScriptToEvaluateOnNewDocument', {
    source: `HTMLCanvasElement.prototype.getContext = function() { return null; };`
  })
  await send('Page.navigate', { url: pathToFileURL(viewerPath).href })
  const noWebgl = await waitFor(send, `(() => {
    const m = document.querySelector('#message')?.textContent?.trim() || '';
    if (!m || m.startsWith('Open this file')) return null;
    return { message: m, mainHidden: document.querySelector('main').hidden, footerHidden: document.querySelector('footer').hidden };
  })()`)
  await send('Page.removeScriptToEvaluateOnNewDocument', { identifier: script.identifier })
  if (noWebgl.mainHidden || !noWebgl.footerHidden || !noWebgl.message.includes('WebGL 2 is unavailable')) {
    throw new Error(`Unexpected missing-WebGL state: ${JSON.stringify(noWebgl)}`)
  }
  results.missingWebgl = noWebgl

  if (errors.length > 0) {
    throw new Error(`Uncaught browser errors: ${errors.join('; ')}`)
  }
  results.ok = true
  results.errors = errors
  console.log(JSON.stringify(results, null, 2))
  ws.close()
} finally {
  chrome.kill('SIGTERM')
}
