"""Reimport a joined skin and measure a named rest-space joint fixture.

blender -b -t 2 --python-exit-code 1 -P fused_join.py -- FILE.glb FIXTURE.json OUTPUT.json
"""
import argparse
import hashlib
import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Matrix,Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0,str(Path(__file__).resolve().parent))
from axilla_controls import world_points


def unit(vector):
    return vector/np.linalg.norm(vector)


def capture_ring(rest,faces,tree,axis,medial,center,radius,count):
    basis=np.stack([medial,np.cross(axis,medial)],axis=1)
    ids,bary,angles=[],[],[]
    for i in range(count):
        angle=i*2*np.pi/count
        direction=basis @ [np.cos(angle),np.sin(angle)]
        hit,normal,index,dist=tree.ray_cast(Vector(center),Vector(direction),radius)
        if hit is None or normal.dot(Vector(direction))<=0:
            continue
        tri=faces[index]
        p=rest[tri]
        u,v=np.linalg.lstsq((p[1:]-p[0]).T,np.array(hit)-p[0],rcond=None)[0]
        ids.append(tri)
        bary.append([1-u-v,u,v])
        angles.append(i)
    ids=np.array(ids,dtype=int).reshape(-1,3)
    bary=np.array(bary).reshape(-1,3,1)
    p=(rest[ids]*bary).sum(1)
    project=None if len(ids)!=count else np.linalg.pinv((p-p.mean(0))@basis)
    return ids,bary,angles,p,project


def ring_ratios(ring,pos):
    ids,bary,angles,p,project=ring
    if project is None:
        return None
    q=(pos[ids]*bary).sum(1)
    fit=project@(q-q.mean(0))
    half=len(q)//2
    chords=np.linalg.norm(q[:half]-q[half:],axis=1)/np.linalg.norm(p[:half]-p[half:],axis=1)
    # Intrinsic 3D diameter and directly measured opposite material chord.
    return float(np.linalg.svd(fit,compute_uv=False)[-1]),float(chords.min())


def new_pairs(pos,faces,canonical,indices,lower,upper):
    # Use dynamic AABBs to include nonlocal surfaces entering the named patch.
    verts=np.unique(faces[indices])
    low=pos[verts].min(0); high=pos[verts].max(0)
    nearby=np.flatnonzero(np.all((upper>=low)&(lower<=high),axis=1))
    def tree(selected):
        vertices,remap=np.unique(faces[selected],return_inverse=True)
        return BVHTree.FromPolygons(pos[vertices].tolist(),remap.reshape(-1,3).tolist(),all_triangles=True)
    hits=tree(indices).overlap(tree(nearby))
    if not hits:
        return np.empty((0,2),dtype=int)
    a,b=np.array(hits,dtype=int).T
    pair=np.sort(np.stack([indices[a],nearby[b]],axis=1),axis=1)
    pair=pair[pair[:,0]!=pair[:,1]]
    if not len(pair):
        return pair
    left,right=canonical[faces[pair[:,0]]],canonical[faces[pair[:,1]]]
    adjacent=np.any(left[:,:,None]==right[:,None,:],axis=(1,2))
    return np.unique(pair[~adjacent],axis=0)


def angle_degrees(points):
    a,b,c=points
    return np.degrees(np.arccos(np.clip(np.dot(unit(a-b),unit(c-b)),-1,1)))


def main():
    arg=argparse.ArgumentParser(description=__doc__)
    for key in ("asset","fixture","output"):
        arg.add_argument(key,type=Path)
    arg.add_argument("--clips",nargs="*")
    arg.add_argument("--expect",choices=("pass","fail","report"),default="pass")
    opts=arg.parse_args(sys.argv[sys.argv.index("--")+1:])
    cfg=json.loads(opts.fixture.read_text())
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene=bpy.context.scene
    scene.render.fps=30
    bpy.ops.import_scene.gltf(filepath=str(opts.asset.resolve()))
    arm,=[o for o in scene.objects if o.type=="ARMATURE"]
    skin,=[o for o in scene.objects if o.type=="MESH" and cfg["mesh_name_contains"] in o.name.lower()]
    arm.animation_data.action=None
    for t in arm.animation_data.nla_tracks:t.mute=True
    def reset():
        for b in arm.pose.bones:b.matrix_basis=Matrix.Identity(4)
        bpy.context.view_layer.update()
    reset()
    rest=world_points(skin)
    skin.data.calc_loop_triangles()
    faces=np.array([f.vertices[:] for f in skin.data.loop_triangles])
    _,canonical=np.unique(np.round(rest,6),axis=0,return_inverse=True)
    centers=rest[faces].mean(1)
    tree=BVHTree.FromPolygons(rest,faces,all_triangles=True)
    sides=list(cfg["sides"])
    assert len(sides)==2
    joints={}
    def heads(side):
        return np.array([list(arm.matrix_world@arm.pose.bones[n].head) for n in cfg["sides"][side]])
    for i,side in enumerate(sides):
        start,elbow,end=heads(side)
        axis=unit(end-elbow)
        length=np.linalg.norm(end-elbow)
        med=heads(sides[1-i])[1]-elbow
        med=unit(med-med.dot(axis)*axis)
        v=(centers-elbow)/length
        t=v@axis
        rad=v-t[:,None]*axis
        lo,hi=cfg["patch_station_range"]
        sel=np.flatnonzero((t>=lo)&(t<=hi)&(rad@med>=0)&(np.linalg.norm(rad,axis=1)<=cfg["patch_max_radius"]))
        if len(sel)<3:raise ValueError("Empty or unresolved material patch: "+side)
        rings=[capture_ring(rest,faces,tree,axis,med,elbow+f*(end-elbow),cfg["section_max_radius"]*length,
                            cfg["ring_samples"]) for f in cfg["section_stations"]]
        joints[side]=sel,rings
    def signed_angle(side):
        # Sign identifies crossing through sagittal extension. Use rig pairing to
        # establish the same bilateral lateral axis in the fixture's rest frame.
        a,b,c=heads(side)
        p=a-b
        q=c-b
        p=p-p.dot(lateral_axis)*lateral_axis
        q=q-q.dot(lateral_axis)*lateral_axis
        return float(np.degrees(np.arctan2(np.dot(np.cross(p,q),lateral_axis),p.dot(q))))
    lateral_axis=unit(heads(sides[0])[1]-heads(sides[1])[1])
    def observe():
        pos=world_points(skin)
        p=pos[faces]
        lower=p.min(1); upper=p.max(1)
        result={}
        for side,(sel,rings) in joints.items():
            pairs=new_pairs(pos,faces,canonical,sel,lower,upper)
            result[side]={"pairs":len(pairs),"first_pair":pairs[0].tolist() if len(pairs) else None,
                          "angle":float(angle_degrees(heads(side))),"signed_sagittal_angle":signed_angle(side),
                          "sections":[ring_ratios(ring,pos) for ring in rings]}
        return result
    report={"asset_sha256":hashlib.sha256(opts.asset.read_bytes()).hexdigest(),
            "fixture_sha256":hashlib.sha256(opts.fixture.read_bytes()).hexdigest(),"fixture":cfg,
            "patches":{k:{"triangles":len(v[0]),"ring_directions":[r[2] for r in v[1]]} for k,v in joints.items()},
            "rest":observe(),"held":{},"held_matched":{},"held_historical":{},"clips":{}}
    for side in sides:
        a,joint,c=heads(side)
        # Flex towards smaller included angle using the actual local bend plane.
        axis=unit(np.cross(c-joint,a-joint))
        bone=arm.pose.bones[cfg["sides"][side][1]]
        local=(arm.matrix_world @ bone.matrix).to_3x3().inverted()@Vector(axis)
        native=bone.matrix.inverted().to_3x3()@Vector((1,0,0))
        target=cfg["matched_included_degrees"]
        controls=(("held",local,cfg["held_bend_degrees"]),
                  ("held_matched",local,angle_degrees(heads(side))-target),
                  ("held_historical",native,cfg["historical_x_degrees"]))
        for key,basis,rotation in controls:
            bone.matrix_basis=Matrix.Rotation(np.radians(rotation),4,basis.normalized())
            bpy.context.view_layer.update()
            row=observe()[side]
            row["applied_rotation_degrees"]=float(rotation)
            if key=="held_matched":
                assert abs(target-row["angle"])<.01 and row["signed_sagittal_angle"]*report["rest"][side]["signed_sagittal_angle"]>0, row
            report[key][side]=row
            reset()
    for name in cfg["clips"] if opts.clips is None else opts.clips:
        track=arm.animation_data.nla_tracks[name]
        for other in arm.animation_data.nla_tracks:other.mute=(other!=track)
        s=track.strips[0]
        frames=np.arange(s.frame_start,s.frame_end+.001,cfg["frame_step"])
        out={k:{"samples":len(frames),"intersecting_samples":0,"peak_pairs":0,
                "events":[],"deepest_bend":{"angle":180},"stations":[{} for x in cfg["section_stations"]]} for k in sides}
        for frame in frames:
            scene.frame_set(int(frame),subframe=float(frame%1))
            for side,r in observe().items():
                d=out[side]
                if r["pairs"]:
                    d["events"].append([frame,r["pairs"],r["first_pair"]])
                    d["intersecting_samples"]+=1
                d["peak_pairs"]=max(r["pairs"],d["peak_pairs"])
                if r["angle"]<d["deepest_bend"]["angle"]:
                    d["deepest_bend"]={"angle":r["angle"],"frame":frame,"pairs":r["pairs"],"sections":r["sections"]}
                for station,values in zip(d["stations"],r["sections"]):
                    if values is None:continue
                    for key,value in zip(("minor_diameter","opposite_chord"),values):
                        if key not in station or value<station[key]["ratio"]:
                            station[key]={"ratio":value,"frame":frame}
        report["clips"][name]=out
        opts.output.write_text(json.dumps(report,indent=2)+"\n")
    def passed(row):
        values=row["sections"]
        return row["pairs"]<=cfg["maximum_pairs"] and all(x and x[0]>=cfg["minimum_minor_diameter_ratio"] for x in values)
    passed_clips=all(d["peak_pairs"]<=cfg["maximum_pairs"] and all(
        s and s["minor_diameter"]["ratio"]>=cfg["minimum_minor_diameter_ratio"] for s in d["stations"])
        for c in report["clips"].values() for d in c.values())
    report["pass"]=bool(passed_clips and all(map(passed,report["rest"].values())) and all(map(passed,report["held"].values())) and all(map(passed,report["held_matched"].values())))
    opts.output.write_text(json.dumps(report,indent=2)+"\n")
    print(opts.output,report["pass"])
    if opts.expect != "report" and (opts.expect=="pass") != report["pass"]:
        raise RuntimeError(f"Fixture expected {opts.expect}, observed pass={report['pass']}")


if __name__=="__main__":
    main()
