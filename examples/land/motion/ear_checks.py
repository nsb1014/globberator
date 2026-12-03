"""Audit pendant ears on a clean GLB import. Coordinates and distances use scene units.

blender -b -t 2 --python-exit-code 1 -P ear_checks.py -- ASSET.glb REPORT.json
"""
import argparse
import hashlib
import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Matrix
from mathutils.bvhtree import BVHTree
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

sys.path.insert(0,str(Path(__file__).resolve().parent))
from axilla_controls import world_points

CONTACT = .002
STATIONS = (.04,.25,.5,.75,.96)


def triangles(mesh):
    mesh.data.calc_loop_triangles()
    return np.array([tuple(t.vertices) for t in mesh.data.loop_triangles])


def ear_islands(parts, vertices, faces):
    # Identify connected material including head-weighted root vertices. GLB
    # may split faces at UV/normal seams. Weld only for topology, never for motion.
    _, welded = np.unique(vertices.round(6),axis=0,return_inverse=True)
    adjacent = welded[faces[:,[0,1,2,0]]]
    graph = coo_matrix((np.ones(len(faces)*3), (adjacent[:,:-1].ravel(),adjacent[:,1:].ravel())),
                       shape=(welded.max()+1,welded.max()+1))
    _,components=connected_components(graph,directed=False)
    labels=components[welded]
    result={}
    for side in ("L","R"):
        groups={g.index for g in parts.vertex_groups if g.name.startswith("P_head_ear_"+side)}
        seeds=[v.index for v in parts.data.vertices if any(g.group in groups and g.weight>.2 for g in v.groups)]
        if not seeds:
            raise ValueError("Missing ear groups for "+side)
        target=np.bincount(labels[seeds]).argmax()
        ids=np.flatnonzero(labels==target)
        fids=np.flatnonzero(labels[faces[:,0]]==target)
        local=np.searchsorted(ids,faces[fids])
        p=vertices[ids]
        s=(p[:,2].max()-p[:,2])/np.ptp(p[:,2])
        side_sign=1 if p[:,0].mean()>0 else -1
        normal=np.cross(p[local[:,1]]-p[local[:,0]],p[local[:,2]]-p[local[:,0]])
        vn=np.zeros_like(p)
        for k in range(3):
            np.add.at(vn,local[:,k],normal)
        # Station averages sample unique material positions equally at seams.
        _,uniq=np.unique(welded[ids],return_index=True)
        stations=[uniq[np.abs(s[uniq]-v)<=.04] for v in STATIONS]
        if any(not len(a) for a in stations):raise ValueError("Unresolved ear station")
        edges=np.unique(np.sort(np.concatenate([local[:,[0,1]],local[:,[1,2]],local[:,[2,0]]]),axis=1),axis=0)
        lengths=np.linalg.norm(p[edges[:,0]]-p[edges[:,1]],axis=1)
        valid=lengths>1e-5
        result[side]={"ids":ids,"faces":local,"face_ids":fids,"s":s,"outer":vn[:,0]*side_sign>0,
                      "stations":stations,"edges":edges[valid],"lengths":lengths[valid],"rest":p,
                      "sign":side_sign,"unique":uniq,"welded":welded[ids]}
    assert not np.intersect1d(result["L"]["ids"],result["R"]["ids"]).size
    return result


def fit_rigid(a,b):
    a0,b0=a.mean(0),b.mean(0)
    U,_,V=np.linalg.svd((a-a0).T@(b-b0))
    rot=U@V
    if np.linalg.det(rot)<0:
        U[:,-1]*=-1
        rot=U@V
    return rot,b0-a0@rot


def angle(a,b):
    return float(np.degrees(np.arccos(np.clip(a.dot(b)/np.linalg.norm(a)/np.linalg.norm(b),-1,1))))


def crossing_stations(contacts,ear_faces,ear_points,station,body_faces,body_points):
    """Material-coordinate interval where each pair actually intersects.

    Clip each triangle's edges against the opposite triangle. A centroid
    can lie on the free blade while its actual crossing is in the root seat.
    """
    if not contacts:
        return np.empty((0,2)),0
    pairs=np.asarray(contacts,dtype=int)
    local=ear_faces[pairs[:,0]]
    outer=ear_points[local]
    inner=body_points[body_faces[pairs[:,1]]]
    material=station[local]
    low=np.full(len(pairs),np.inf)
    high=-low
    for swap,(first,second) in enumerate(((outer,inner),(inner,outer))):
        p=second[:,0]
        u=second[:,1]-p;v=second[:,2]-p
        n=np.cross(u,v)
        uu=np.einsum("ij,ij->i",u,u); vv=np.einsum("ij,ij->i",v,v); uv=np.einsum("ij,ij->i",u,v)
        det=uu*vv-uv*uv
        for start,end in ((0,1),(1,2),(2,0)):
            a=first[:,start];d=first[:,end]-a
            denom=np.einsum("ij,ij->i",n,d)
            t=np.divide(np.einsum("ij,ij->i",n,p-a),denom,out=np.full(len(d),np.nan),where=np.abs(denom)>1e-16)
            w=a+t[:,None]*d-p
            wu=np.einsum("ij,ij->i",w,u);wv=np.einsum("ij,ij->i",w,v)
            x=np.divide(wu*vv-wv*uv,det,out=np.full(len(w),np.nan),where=det>1e-24)
            y=np.divide(wv*uu-wu*uv,det,out=np.full(len(w),np.nan),where=det>1e-24)
            keep=(t>=-1e-5)&(t<=1+1e-5)&(x>=-1e-5)&(y>=-1e-5)&(x+y<=1+1e-5)
            if swap:
                hit=material[:,0]+x*(material[:,1]-material[:,0])+y*(material[:,2]-material[:,0])
            else:
                hit=material[:,start]+t*(material[:,end]-material[:,start])
            low[keep]=np.minimum(low[keep],hit[keep]);high[keep]=np.maximum(high[keep],hit[keep])
    missing=~np.isfinite(low)
    # Count and conservatively include the entire material triangle for a
    # coplanar or numerically unresolved crossing rather than dropping it.
    low[missing]=material[missing].min(1);high[missing]=material[missing].max(1)
    return np.column_stack((low,high)),int(missing.sum())


def observe_ear(ear, surface, skin_tree, ear_tree, host_head_share, inverse_head, skin_faces, body):
    p=surface[ear["ids"]]
    q=p@inverse_head[:3,:3].T+inverse_head[:3,3]
    r=ear["rest"]
    s=ear["s"]
    unique=ear["unique"]
    centers=np.array([q[k].mean(0) for k in ear["stations"]])
    neutral=np.array([r[k].mean(0) for k in ear["stations"]])
    basal=unique[s[unique]<=.20]
    rot,offset=fit_rigid(r[basal],q[basal])
    residual=centers[-1]-(neutral[-1]@rot+offset)
    delta=centers-neutral
    # Magnitudes and sign are relative to the head-transformed neutral material pose.
    signed_delta=delta*np.array([ear["sign"],-1.,1.])
    edges=ear["edges"]
    stretch=np.linalg.norm(q[edges[:,0]]-q[edges[:,1]],axis=1)/ear["lengths"]-1
    ei=int(np.argmax(np.abs(stretch)))
    lengthwise=np.abs(r[edges[:,0],2]-r[edges[:,1],2])/ear["lengths"]>.65
    strain_bands={}
    for label,test in (("lengthwise",lengthwise),("across",~lengthwise)):
        strain_bands[label]={"min":float(stretch[test].min()),"max":float(stretch[test].max()),
                             "p05":float(np.quantile(stretch[test],.05)),"p95":float(np.quantile(stretch[test],.95))}

    v1=centers[2]-centers[0];v2=centers[4]-centers[2]
    v1r=neutral[2]-neutral[0];v2r=neutral[4]-neutral[2]
    world_scale=np.linalg.inv(inverse_head[:3,:3])
    down=np.array([0.,0.,-1.])
    def angles(a,b):
        return [float(np.degrees(np.arctan2(ear["sign"]*v[0],-v[2]))) for v in (a,b)]
    a0,a1=angles(v1,v2);n0,n1=angles(v1r,v2r)
    row={"station_displacement_out_forward_up":signed_delta.tolist(),
         "root_center_shift":float(np.linalg.norm(delta[0])),
         "tip_from_basal_rigid":float(np.linalg.norm(residual)),
         "world_down_angle_deg":angle(world_scale@(centers[-1]-centers[0]),down),
         "rigid_head_world_down_angle_deg":angle(world_scale@(neutral[-1]-neutral[0]),down),
         "shaft_bend_change_deg":angle(v1,v2)-angle(v1r,v2r),
         "distal_minus_proximal_outward_bend_deg":float(((a1-a0-n1+n0+180)%360)-180),
         "centerline_length_ratio":float(np.linalg.norm(np.diff(centers,axis=0),axis=1).sum()/
                                        np.linalg.norm(np.diff(neutral,axis=0),axis=1).sum()),
         "edge_abs_strain_p95":float(np.quantile(np.abs(stretch),.95)),
         "edge_abs_strain_max":float(abs(stretch[ei])),
         "edge_strain_by_orientation":strain_bands,
         "edge_witness_rest_station":float(s[edges[ei]].mean()),
         "edge_witness_rest_length":float(ear["lengths"][ei]),
         "edge_signed_strain_worst":float(stretch[ei]),
         "edge_witness_parts_ids":ear["ids"][edges[ei]].tolist()}
    # Signed nearest distance for each unique material vertex. Retain actual
    # skin triangle and position for localized follow-up. Near tangencies are
    # separately labeled, since a sign flip can occur at numerical clearance.
    d=np.empty(len(unique))
    host=np.empty(len(unique),dtype=int)
    for index,idx in enumerate(unique):
        pt,normal,tri,distance=skin_tree.find_nearest(p[idx])
        d[index]=-distance if np.dot(p[idx]-np.array(pt),np.array(normal))<0 else distance
        host[index]=tri
    contacts=ear_tree.overlap(skin_tree)
    local=ear["faces"]
    self_pairs=np.asarray(ear_tree.overlap(ear_tree),dtype=int).reshape(-1,2)
    self_pairs=self_pairs[self_pairs[:,0]<self_pairs[:,1]]
    if len(self_pairs):
        left,right=ear["welded"][local[self_pairs[:,0]]],ear["welded"][local[self_pairs[:,1]]]
        self_pairs=self_pairs[~np.any(left[:,:,None]==right[:,None,:],axis=(1,2))]
    row["self_pairs"]=len(self_pairs)
    row["self_witness_parts_faces"]=ear["face_ids"][self_pairs[0]].tolist() if len(self_pairs) else None
    ranges,unresolved=crossing_stations(contacts,ear["faces"],p,s,skin_faces,body)
    row["max_intersecting_station"]=float(ranges[:,1].max()) if len(ranges) else None
    row["unresolved_intersection_locations"]=unresolved
    row["bands"]={}
    edge_station=s[edges].mean(1)
    for name,lo,hi in (("seat",0.,.2),("emergence",.2,.35),("free",.35,1.001),("tip",.75,1.001)):
        mask=(s[unique]>=lo)&(s[unique]<hi)
        sel=np.flatnonzero(mask)
        if not len(sel):raise ValueError("Unresolved ear band "+name)
        ci=int(sel[np.argmin(d[sel])]);ii=int(unique[ci])
        inband=(edge_station>=lo)&(edge_station<hi)
        region=stretch[inband]
        row["bands"][name]={
            "strain_min":float(region.min()),"strain_max":float(region.max()),
            "strain_abs_p95":float(np.quantile(np.abs(region),.95)),
            "vertices":len(sel),"inside":int(np.sum(d[sel]<0)),
            "penetrating":int(np.sum(d[sel]<-CONTACT)),"within_contact_band":int(np.sum(abs(d[sel])<=CONTACT)),
            "outer_penetrating":int(np.sum((d[sel]<-CONTACT)&ear["outer"][unique[sel]])),
            "min_signed":float(d[sel].min()),"max_signed":float(d[sel].max()),
            "penetrating_head_dominant":int(np.sum((d[sel]<-CONTACT)&(host_head_share[host[sel]]>=.5))),
            "witness_head_weight":float(host_head_share[host[ci]]),
            "intersection_pairs":int(np.sum((ranges[:,1]>=lo)&(ranges[:,0]<hi))),
            "witness_parts_vertex":int(ear["ids"][ii]),"witness_station":float(s[ii]),
            "witness_rest_xyz":r[ii].tolist(),"witness_skin_face":int(host[ci]),
        }
    cap=unique[s[unique]<.04]
    dc=d[s[unique]<.04]
    row["upper_cap"]={"vertices":len(cap),"buried":int(np.count_nonzero(dc<0)),
                      "max_signed":float(dc.max())}
    return row


def summarize(report):
    out={"sha256":report["sha256"],"step_frames":report["step_frames"],"ears":report["ears"],
         "rest":report["rest"],"clips":{}}
    for name,clip in report["clips"].items():
        rows=clip["rows"]
        if not rows:
            raise ValueError(f"No ear samples for clip {name!r}")
        frames=np.array([r["frame"] for r in rows])
        info={"samples":len(rows),"span":[frames[0],frames[-1]],
              "ear_to_ear_peak_pairs":max(r["ear_to_ear"]["intersection_pairs"] for r in rows),
              "ear_to_ear_AABB_gap_lower_bound":min(r["ear_to_ear"]["AABB_clearance_lower_bound"] for r in rows)}
        for side in ("L","R"):
            sequence=[r[side] for r in rows]
            trajectory=np.array([r["station_displacement_out_forward_up"] for r in sequence])
            tip=trajectory[:,-1,:]
            def peak(key, fn=max):
                i=fn(range(len(rows)),key=lambda i:sequence[i][key])
                return {"frame":frames[i],"value":sequence[i][key]}
            dt=report["step_frames"]/report["fps"]
            seam = float(np.linalg.norm((tip[1]-tip[0])-(tip[-1]-tip[-2]))) if len(tip) >= 2 else None
            other_inc=np.linalg.norm(np.diff(tip,n=2,axis=0),axis=1)
            d={"tip_axis_min":tip.min(0).tolist(),"tip_axis_max":tip.max(0).tolist(),
               "tip_first_last_distance":float(np.linalg.norm(tip[0]-tip[-1])),
               "max_station_first_last_distance":float(np.linalg.norm(trajectory[0]-trajectory[-1],axis=1).max()),
               "tip_seam_increment_difference":seam,
               "tip_seam_velocity_difference_per_second":seam / dt if seam is not None else None,
               "tip_interior_increment_difference_p95":float(np.quantile(other_inc,.95)) if other_inc.size else None,
               "tip_interior_increment_difference_max":float(other_inc.max()) if other_inc.size else None,
               "peak_root_shift":peak("root_center_shift"),"nonrigid_tip":peak("tip_from_basal_rigid"),
               "bend_change_range_deg":[peak("shaft_bend_change_deg",min),peak("shaft_bend_change_deg")],
               "outward_bend_range_deg":[peak("distal_minus_proximal_outward_bend_deg",min),peak("distal_minus_proximal_outward_bend_deg")],
               "centerline_length_ratio_range":[peak("centerline_length_ratio",min),peak("centerline_length_ratio")],
               "peak_p95_abs_edge_strain":peak("edge_abs_strain_p95"),
               "peak_abs_edge_strain":peak("edge_abs_strain_max"),
               "station_axis_max_frames":frames[trajectory.argmax(0)].tolist(),
               "station_axis_min_frames":frames[trajectory.argmin(0)].tolist(),
               "minimum_buried_upper_cap":min(x["upper_cap"]["buried"] for x in sequence),
               "cap_vertices":sequence[0]["upper_cap"]["vertices"],
               "worst_cap_signed":max(x["upper_cap"]["max_signed"] for x in sequence),"bands":{}}
            if "self_pairs" in sequence[0]:
                d["max_self_intersections"]=peak("self_pairs")
                extra=np.array([x["world_down_angle_deg"]-x["rigid_head_world_down_angle_deg"] for x in sequence])
                d["dynamic_minus_head_rigid_world_gravity_deg"]={"min":float(extra.min()),"min_frame":frames[extra.argmin()],
                                                                "max":float(extra.max()),"max_frame":frames[extra.argmax()]}
            if "edge_strain_by_orientation" in sequence[0]:
                d["strain_summary"]={key:{
                    v:(min if v in ("min","p05") else max)(x["edge_strain_by_orientation"][key][v] for x in sequence)
                    for v in ("min","max","p05","p95")} for key in ("lengthwise","across")}
            for band in ("seat","emergence","free","tip"):
                vals=[r["bands"][band] for r in sequence]
                worst=min(range(len(rows)),key=lambda i:vals[i]["min_signed"])
                d["bands"][band]={"min_signed":vals[worst]["min_signed"],"frame":frames[worst],
                    "witness":vals[worst],"peak_pairs":max(r["intersection_pairs"] for r in vals),
                    "intersection_samples":sum(r["intersection_pairs"]>0 for r in vals),
                    "deep_penetration_samples":sum(r["penetrating"]>0 for r in vals),
                    "within_contact_band_samples":sum(r["within_contact_band"]>0 for r in vals),
                    "max_buried_outer_vertices":max(r["outer_penetrating"] for r in vals)}
                if "strain_min" in vals[0]:
                    d["bands"][band]["strain_envelope"]={
                        "min":min(r["strain_min"] for r in vals),"max":max(r["strain_max"] for r in vals),
                        "peak_p95_absolute":max(r["strain_abs_p95"] for r in vals)}

            info[side]=d
        out["clips"][name]=info
    observations=[report["rest"]]+[row for clip in report["clips"].values() for row in clip["rows"]]
    clean={"all_upper_cap_vertices_buried":True,"no_free_ear_to_skin_crossing":True,
           "no_free_vertex_deeper_than_contact_band":True,"no_ear_self_crossing":True,"no_ear_to_ear_crossing":True}
    for obs in observations:
        clean["no_ear_to_ear_crossing"] &= obs["ear_to_ear"]["intersection_pairs"]==0
        for side in ("L","R"):
            r=obs[side];cap=r["upper_cap"]
            clean["all_upper_cap_vertices_buried"] &= cap["buried"]==cap["vertices"]
            clean["no_free_ear_to_skin_crossing"] &= r["bands"]["free"]["intersection_pairs"]==0
            clean["no_free_vertex_deeper_than_contact_band"] &= r["bands"]["free"]["penetrating"]==0
            clean["no_ear_self_crossing"] &= r.get("self_pairs",-1)==0
    out["sampled_geometry_checks"]=clean
    return out


def blade_attitude(ear,q):
    """Measure the actual blade roll after taking out local bend (swing)."""
    rest=ear["rest"]
    groups=ear["stations"]
    a=np.stack([rest[g].mean(0) for g in groups])
    b=np.stack([q[g].mean(0) for g in groups])
    result=[]
    for j in (1,2,3):
        ids=groups[j];y=rest[ids,1]
        front=ids[y<=np.quantile(y,.18)]
        rear=ids[y>=np.quantile(y,.82)]
        u=rest[front].mean(0)-rest[rear].mean(0)
        v=q[front].mean(0)-q[rear].mean(0)
        axis=a[j+1]-a[j-1];axis/=np.linalg.norm(axis)
        current=b[j+1]-b[j-1];current/=np.linalg.norm(current)
        k=np.cross(axis,current)
        swung=u+np.cross(k,u)+np.cross(k,np.cross(k,u))/(1+axis.dot(current))
        swung-=current.dot(swung)*current
        projected=v-current.dot(v)*current
        theta=np.degrees(np.arctan2(current.dot(np.cross(swung,projected)),swung.dot(projected)))
        result.append({"station":STATIONS[j],"anatomical_roll_deg":float(theta*ear["sign"]),
                       "frontal_chord_width":float(abs(v[0])),"lateral_chord_width":float(abs(v[1])),
                       "chord_length_ratio":float(np.linalg.norm(v)/np.linalg.norm(u))})
    return result


def orientation_report(asset,out,clips,step,scene,arm,parts,ears,neutral_head):
    data={"sha256":hashlib.sha256(asset.read_bytes()).hexdigest(),"step_frames":step,
          "measure":"Signed twist of fixed anterior/posterior margin chord about posed material centerline after minimal rest-to-pose tangent alignment. Sign mirrored for homologous sides. Frontal/lateral widths are head-relative projected chord spans.","clips":{}}
    for name in clips:
        track=arm.animation_data.nla_tracks[name]
        for other in arm.animation_data.nla_tracks:other.mute=(other!=track)
        strip=track.strips[0]
        frames=np.append(np.arange(strip.frame_start,strip.frame_end,step),strip.frame_end)
        rows=[]
        for f in frames:
            scene.frame_set(int(f),subframe=float(f%1))
            pos=world_points(parts)
            undo=np.asarray(neutral_head@(arm.matrix_world@arm.pose.bones["P_head"].matrix).inverted())
            q=pos@undo[:3,:3].T+undo[:3,3]
            rows.append({"frame":float(f),**{s:blade_attitude(e,q[e["ids"]]) for s,e in ears.items()}})
        data["clips"][name]=rows
    out.write_text(json.dumps(data,separators=(",",":")))


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("asset",type=Path);p.add_argument("out",type=Path)
    p.add_argument("--clips",nargs="+",default=["idle","walk","run","sniff"])
    p.add_argument("--step",type=float,default=.5)
    p.add_argument("--summarize-existing",action="store_true")
    p.add_argument("--orientation",action="store_true")
    p.add_argument("--require-clear",action="store_true")
    args=p.parse_args(sys.argv[sys.argv.index("--")+1:])
    if args.summarize_existing:
        report=json.loads(args.out.read_text())
        assert report["sha256"]==hashlib.sha256(args.asset.read_bytes()).hexdigest()
        args.out.with_suffix(".summary.json").write_text(json.dumps(summarize(report),indent=2)+"\n")
        return
    if args.step<=0:raise ValueError("Frame step must be positive")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene=bpy.context.scene;scene.render.fps=30
    bpy.ops.import_scene.gltf(filepath=str(args.asset.resolve()))
    arm,=[o for o in scene.objects if o.type=="ARMATURE"]
    skin,=[o for o in scene.objects if o.type=="MESH" and "skin" in o.name.lower()]
    parts,=[o for o in scene.objects if o.type=="MESH" and "parts" in o.name.lower()]
    ad=arm.animation_data;ad.action=None
    for track in ad.nla_tracks:track.mute=True
    for b in arm.pose.bones:b.matrix_basis=Matrix.Identity(4)
    bpy.context.view_layer.update()
    rest=world_points(parts)
    ears=ear_islands(parts,rest,triangles(parts))
    skin_faces=triangles(skin)
    head_group=skin.vertex_groups.get("P_head")
    head_w=np.array([sum(g.weight for g in v.groups if head_group and g.group==head_group.index)
                     for v in skin.data.vertices])
    host_head_share=head_w[skin_faces].mean(1)
    neutral_head=arm.matrix_world@arm.data.bones["P_head"].matrix_local
    if args.orientation:
        orientation_report(args.asset,args.out,args.clips,args.step,scene,arm,parts,ears,neutral_head)
        return
    def observe():
        surface=world_points(parts);body=world_points(skin)
        tree=BVHTree.FromPolygons(body,skin_faces,all_triangles=True)
        undo=np.asarray(neutral_head@(arm.matrix_world@arm.pose.bones["P_head"].matrix).inverted())
        trees={k:BVHTree.FromPolygons(surface[e["ids"]],e["faces"],all_triangles=True) for k,e in ears.items()}
        obs={k:observe_ear(e,surface,tree,trees[k],host_head_share,undo,skin_faces,body) for k,e in ears.items()}
        earpts=[surface[e['ids']] for e in ears.values()]
        low=np.maximum(earpts[0].min(0),earpts[1].min(0))
        high=np.minimum(earpts[0].max(0),earpts[1].max(0))
        pairs=trees["L"].overlap(trees["R"]) if np.all(high>=low) else []
        head=arm.matrix_world@arm.pose.bones["P_head"].matrix
        forward=np.linalg.inv(undo[:3,:3])@np.array([0.,-1.,0.])
        obs["head_world"]={"xyz":list(head.translation),"pitch_degrees":float(np.degrees(np.arctan2(forward[2],np.linalg.norm(forward[:2]))))}
        obs["ear_to_ear"]={"intersection_pairs":len(pairs),"AABB_clearance_lower_bound":float(np.linalg.norm(np.maximum(low-high,0.)))}
        return obs
    report={"sha256":hashlib.sha256(args.asset.read_bytes()).hexdigest(),"asset":args.asset.name,
            "fps":30,"step_frames":args.step,"contact_band":CONTACT,"station_centers":STATIONS,
            "bands":"Rest height normalized from crown to tip. Seat [0,.20); emergence [.20,.35); free [.35,1]; tip [.75,1].",
            "notes":"Positive clearance outside fused skin. The 0.002 contact band reports proximity and does not erase triangle intersections. Signed axes in head-transported neutral Blender coordinates: outward, forward (-Y), up (+Z).",
            "ear_bones":[b.name for b in arm.pose.bones if "ear" in b.name.lower()],
            "ears":{k:{"vertices":len(e['ids']),"unique":len(e['unique']),"triangles":len(e['faces']),
                      "span":float(np.ptp(e['rest'][:,2])),"side_sign":e['sign']} for k,e in ears.items()},
            "rest":observe(),"clips":{}}
    args.out.write_text(json.dumps(report,separators=(",",":")))
    for name in args.clips:
        t=ad.nla_tracks[name]
        for other in ad.nla_tracks:other.mute=(other!=t)
        strip=t.strips[0]
        frames=np.append(np.arange(strip.frame_start,strip.frame_end,args.step),strip.frame_end)
        rows=[]
        for f in frames:
            scene.frame_set(int(f),subframe=float(f%1))
            rows.append({"frame":float(f),**observe()})
        report["clips"][name]={"samples":len(rows),"rows":rows}
        args.out.write_text(json.dumps(report,separators=(",",":")))
        args.out.with_suffix(".summary.json").write_text(json.dumps(summarize(report),indent=2)+"\n")
        print(name,len(rows),flush=True)
    checks=summarize(report)["sampled_geometry_checks"]
    print(checks,flush=True)
    if args.require_clear and not all(checks.values()):
        raise RuntimeError("One or more sampled ear geometry checks failed; see summary.")


if __name__=="__main__":
    main()
