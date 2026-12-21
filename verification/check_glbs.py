from pathlib import Path
import json, numpy as np
from globberator.glb import Glb
d=Path(__file__).resolve().parent
a,b,c,e=[Glb(d/(x+'.glb')) for x in ['handoff/dense/creature','handoff/edit/roundtrip/creature','game/baked','corrected/pivot']]
assert json.load(open(d/'verify.json'))['ok']
assert json.load(open(d/'handoff/edit/import.json'))['round_trip']['ok']
assert set(json.load(open(d/'pivot.json'))['differences'])=={'inverse_bind','joint_motion'}
meta=a.json['scenes'][0]['extras']['globberator']
for x in [b,c,e]:
 assert x.json['scenes'][0]['extras']['globberator']==meta
 assert set(x.animations())==set(a.animations())=={'idle','walk'}
 assert all(v.get('extras')==a.animations()[k].get('extras') for k,v in x.animations().items())
m,n=c.skin()[2],e.skin()[2]
paw='fore_paw_L'
delta={k:(np.linalg.inv(n[k])-np.linalg.inv(m[k]))[:3,3] for k in n if np.max(abs(n[k]-m[k]))>1e-5}
assert list(delta)==[paw]
np.testing.assert_allclose(delta[paw],[.005,0,0],atol=1e-6)
chain=next(t for t in json.loads(meta['rigJson'])['chains'] if paw in t['bones'])
print('metadata',chain['joints'][chain['bones'].index(paw)],'corrected',np.linalg.inv(n[paw])[:3,3])
print('bind delta',delta)
for name in ['idle','walk']:
 def pose(x):
  clip=x.animations()[name]
  lo,hi=x.time_range(clip)
  return x.world_pose(clip,(lo+hi)/2)[paw]
 R=pose(a)[:3,:3].T@pose(c)[:3,:3]
 u,_,vt=np.linalg.svd(R)
 R=u@vt
 angle=np.arccos(np.clip((np.trace(R)-1)/2,-1,1))
 print(name,'angle',angle,'pivot displacement',np.linalg.norm(pose(e)[:3,3]-pose(c)[:3,3]))
 np.testing.assert_allclose(R,np.eye(3),atol=1e-5) if name=='idle' else np.testing.assert_allclose(angle,.27,atol=1e-5)
