import json,sys
d=json.load(open(sys.argv[1]))
print('pass',d['pass'])
for g in d['gates']:
    if not g['pass']: print('FAIL',g['gate'])
g=[g for g in d['gates'] if g['gate'].startswith('planted')][0]
for c,feet in g['detail']['clips'].items():
    for f,v in feet.items():
        if isinstance(v,dict) and not v.get('pass',True): print(' slide',c,f,{k:round(v[k],4) for k in ('slide','sink','slideTime','sinkTime') if k in v})
for x in g['detail']['wholeMeshGround']['clips']:
    if not x['pass']: print(' ground',x['clip'],x['lod'],round(x['deepestAtPeakM'],4),'t',round(x['peakTime'],3))
cl=[g for g in d['gates'] if g['gate'].startswith('clips')][0]
for c,v in cl['detail'].get('clips',{}).items():
    if not v.get('pass',True): print(' loop',c,v)
print('missing',cl['detail'].get('missing'))
for f in d['flags']:
    if f.get('severity')=='warning' and 'rest pose' not in (f.get('look') or ''): print('W',f.get('look'))
