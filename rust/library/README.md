# Library data

`animations/` holds 348 eight-frame pose studies across 15 body plans, the
manifest and the ground, air and water decks. `animations list` and
`animations bake` read them. They came from the Python Globberator (MIT).

There is no part library. Build shapes in the recipe: see
`describe --examples` and `describe --part prims`.

## Locked

These files are finalised. `LOCK.json` holds a SHA-256 for every file here,
and `cargo test` fails if any file is changed, added or removed. To change
them on purpose, make the change, regenerate the lock and commit both:

```sh
GB_UPDATE_LOCK=1 cargo test --release -p gb-tools --test library_lock
```

The lock covers the data, not the code that reads it: a change to the
animator can still change what a study produces.
