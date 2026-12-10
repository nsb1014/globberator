# Rust handoff fixture

A coarse Rust beagle for the Rust -> Blender handoff tests. `beagle_dense.glb`
is the single full-clay skinned mesh the handoff imports, and `beagle_game.glb`
is the matching game build the rig check compares it with. Both come from the
`examples/beagle/recipe.json` recipe of
[globberator-rs](https://github.com/nsb1014/globberator-rs) at commit
`60b0bd59014c34bf26501897d0dc0b502d7dc064`:

```sh
globberator build examples/beagle/recipe.json --dense --voxel 0.045 --clips walk,trot,sniff --out dense
globberator build examples/beagle/recipe.json --voxel 0.045 --clips walk,trot,sniff \
  --lods 2000,1000,500 --texture 128 --out game
```

The coarse voxel keeps the files small (14,636 triangles). The fixture still
has what the checks need: walk keyed between 30 fps frames (64 keys in 0.80 s),
trot at 60 keys per second, sniff on the 30 fps grid, clip and scene extras,
socket bones, vertex colours, and three edges shared by four triangles.
Regenerate both files together, with one binary, if the Rust output format changes.
