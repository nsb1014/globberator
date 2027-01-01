---
name: globberator-animate
description: Author or change Globberator walks, flight, swimming, gestures, idles, grips, contact timing and secondary movement. Use when making or editing movement, rather than diagnosing an unknown playback fault.
---

# Animate

Motion is authored for the actual body and its purpose. Direct tracks give precise timed poses; explicit holds steer points within joint authority, not a body trajectory. Plant/release records verified contact, not generated gait. Choose body transfer, support intervals, swing paths and travel together. A stationary goal or a successful reach does not guarantee that the exported sole stays planted. Secondary movement should respond to the main motion rather than obscure it.

For coordinates, units and supported forms, look up `motion.clips.tracks`, `motion.clips.ops.hold`, `motion.clips.ops.plant`, `motion.clips.rootMotion` and the rig's actual ranges, e.g. `describe --motion RECIPE`.

One hand-authored walk clip from the four-leg `hold_loop_four_planted.json` regression rig illustrates constant goal rows during stance and lifted swing rows. This is a specific test rig's terminal origins, not sole heights; `ground:false` isolates loop behavior, not ground clearance. Its offsets and timing are not a preset for another creature.

```json
{"from":"rest","ground":false,"length":1.16,"loop":true,"rootMotion":[[0,0,0,0,0],[1.16,0,0,0.34,0]],"tracks":{"bone:pelvis.translation":{"interpolation":"continuous","keys":[[0,-0.025,-0.012,0],[0.29,0,-0.012,0],[0.58,0.025,-0.012,0],[0.8699999999999999,0,-0.012,0],[1.16,-0.025,-0.012,0]]}},
"ops":[
{"id":"hind_L","op":"hold","limb":"hind_L","to":"scene","turn":true,"end":1.16,"at":[[0,0.343,0.0305,-0.1225],[0.87,0.343,0.0305,-0.1225],[1.015,0.343,0.0955,0.0475],[1.16,0.343,0.0305,0.2175]]},
{"id":"fore_L","op":"hold","limb":"fore_L","to":"scene","turn":true,"end":1.16,"at":[[0,0.343,0.0305,0.1225],[0.145,0.343,0.0955,0.2925],[0.29,0.343,0.0305,0.4625],[1.16,0.343,0.0305,0.4625]]},
{"id":"hind_R","op":"hold","limb":"hind_R","to":"scene","turn":true,"end":1.16,"at":[[0,-0.343,0.0305,-0.2925],[0.29,-0.343,0.0305,-0.2925],[0.435,-0.343,0.0955,-0.1225],[0.58,-0.343,0.0305,0.0475],[1.16,-0.343,0.0305,0.0475]]},
{"id":"fore_R","op":"hold","limb":"fore_R","to":"scene","turn":true,"end":1.16,"at":[[0,-0.343,0.0305,0.2925],[0.58,-0.343,0.0305,0.2925],[0.725,-0.343,0.0955,0.4625],[0.87,-0.343,0.0305,0.6325],[1.16,-0.343,0.0305,0.6325]]}
]}
```

The local pelvis track closes; each scene path advances by the cycle's travel. Look at normal-speed playback, swing and support through the seam, and how the body carries the limbs. For actual authored ground contact, use measured sole points and intended contact intervals; inspect the exported skin. `help try`, `help render`, `help motion audit` and `help video` give relevant viewing options.
