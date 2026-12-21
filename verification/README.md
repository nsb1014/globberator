# Phase 9 independent package checks

All results here use source [4b24ba8f5b0d99713dc1bce89a445ac793a5e464](https://github.com/nsb1014/globberator/commit/4b24ba8f5b0d99713dc1bce89a445ac793a5e464) unless specified. This report does not clear the release. No generated models, images or benchmark packs are committed.

## Extracted packages

The [native Windows job](https://github.com/nsb1014/globberator/actions/runs/50909586350/job/157150509839) used [workflow adfbd75](https://github.com/nsb1014/globberator/blob/adfbd75d2683d1a555e7ed9dc5915427ae4ec54f/.github/workflows/phase9-disposable.yml) on windows-2025. The job fetched the pinned source, verified its SHA, built the GNU Windows target, packaged it and ran the .exe in a fresh path with spaces. Git Bash adapted the two source test scripts for ZIP extraction, native paths, the executable suffix, minimal Windows environment and Chrome profile. The inherited “Linux package smoke” success message is a static string. The actual binary was native Windows. Linux used the unmodified scripts, env -i, paths with spaces and headless Chromium 138. All compiler versions were Rust 1.100.1.

Each Linux run used a fresh extraction and a locked viewer build. The Windows run used only read access to the pinned public source. All three archives reported 1,131 files. All executables reported 0.1.0, earlier in version order than published 0.1.1. Resolve versioning before distribution. The hashes below identify the local and CI builds. No release artifacts were published or downloaded as new candidates. The Windows workspace was ephemeral.

| Target | Archive SHA-256 | CLI seconds | MCP seconds |
| --- | --- | ---: | ---: |
| x86_64-pc-windows-gnu | b3aedbc01188cc066dff9a89420522ca4a580dc8fabab98d8887664b846442f4 | 0.461 | 0.378 |
| x86_64-unknown-linux-musl | 52ffa76139c045e37bb4c55848b34076fe7336de8c5b8499acc058d7713bf3a5 | 1.029 | 0.746 |
| x86_64-unknown-linux-gnu | eea5e30e933c059141eec8337fbf9587a0920b4b6cf7187233a2e921e54d5924 | 0.298 | 0.283 |

- Cargo.lock SHA-256 `2a4b63e6f024f10d3f42ad8fe8200768f091c7780fb7968a5b0d60519a55bdee`
- library/LOCK.json SHA-256 `41ad726b880fef7537c88a401da56c0c62c39d41fc359501098827d2a159fc20`
- Windows executable SHA-256 `ee8f3d7d5171783740d71096b15624c1704d6050402d2db2400ff427ce8457e5`

Each interface made five calls. Both identified reference.region, snout, /parts/1 and /parts/1/params/radii/2. The blank-derived control used a literal-dot pelvis translation track. Side IoU went from 0.987213 to 1.0 and back to 0.987213. The replay used a no-op apply to normalize its baseline before the measured sequence. Undo restored that baseline byte for byte on all three targets. On Linux the baseline and both restored files had SHA-256 `fc323d116b9e223e4810383fd288afaf8f560a881681648a1bc3f364ea49d3f4`. The two interfaces produced matching PNGs and restored the exact baseline overlay. Inspect `workflow project/{cli,mcp}_{before,after,undo_cmp}/overlay_side.png` under the replay directory.

Smoke covered help, guarded downgrade guidance, default/explicit blank, CLI/MCP refusal of the removed starter, local presets, Beagle playback, synthetic export, embedded previews and browser empty, single LOD, three LOD and missing WebGL cases. The curved swimmer with hinged fin and membrane passed audit and check. Refused overwrite preserved SHA-256 `14825f88f6ea12151cb5718bcbaa24be78bab01fca3d087d4b49b17fb81d5e63`. The current package rebuilt the recovered moth. The [published v0.1.1 Linux](https://github.com/nsb1014/globberator/releases/tag/v0.1.1) x64 archive verified against SHA-256 `61777c2ae299fc866c8972b76a180b21e87359d210bdf64e55078dfa200e3c90`. Its own executable rebuilt the same moth recipe with 63 bones and a 0.082 s wingbeat in a new folder. The source hash remained `7950a458c363917e096e0688ca5a66578603378b2138b86b9f1107397994ab1b`.

The independent [strict-validation proposal](https://github.com/nsb1014/globberator/commit/b1621621f106790b3543362e4d2138dede62ed05) is a separate tree based on earlier ad74593. It passed 23 tests covering the new strict diagnostics, benchmark rules, blank defaults, compatibility, legacy controls and library lock. The package checks here do not include that proposal. It checks fixed field names and numeric catalog value types at layout. Existing readers still own variant-specific constraints. This is not an exhaustive schema or a claim about every non-layout command.

Run the following in a clean source checkout with a new absolute work directory outside it. Install the selected Rust target first. Select the headless browser through CHROME_BIN.

```sh
npm ci --prefix rust/tools --ignore-scripts
npm run viewer --prefix rust/tools
T=x86_64-unknown-linux-musl
(cd rust && cargo build --release --locked --target "$T" -p gb-cli && python3 tools/package_cli.py "$T")
bash rust/tools/phase9_package_smoke.sh "$ARCHIVE" "$WORK/clean smoke"
bash rust/tools/phase9_agent_workflow.sh "$ARCHIVE" "$WORK/clean replay"
cd rust
cargo test --locked --release -p gb-cli
cargo test --locked --release -p gb-tools --lib
cargo test --locked --release -p gb-tools --test blank_default --test legacy_controls --test compatibility_v9 --test mount_review_v8 --test library_lock --test benchmark_rules -- --test-threads 2
```

These suites passed 5, 67 and 31 tests respectively. These include the new influence weight and socket basis controls and verbose profiler timeout test. No complete performance claim is made.

## Blender 4.3.2

From the clean source root run `bash /path/to/verification/replay_blender.sh /absolute/new/output` with Blender, Cargo and Python with NumPy installed. It retains the official FK test’s outputs outside Git, runs the documented handoff with controls, verifies the untouched import, performs the test’s walk edit, requires rejection of unbaked keyed FK, runs bake-controls, and ships with exact timing. The additional Blender edit only moves the paw pivot in a copy of the baked scene. Both exports use pf ship --exact.

- The untouched import passed the built-in round trip and hash verification. The FK regression checked 25 poses. Only walk changed in the joint motion and basis comparisons. Midpoint fore_paw_L rotation changed by 0.27000028 radians in walk and less than 0.000001 radians in idle.
- Compared with the baked copy, only fore_paw_L changed its inverse bind, by +0.005000003 m along X. The comparison reported only inverse_bind and joint_motion. Both clips moved at that pivot.
- Scene and animation extras were preserved. The rigJson chain still records X = 0.06516330 m while the corrected bind places the pivot at 0.07016329 m. Treat that metadata as stale after editing. The handoff does not rewrite the source recipe or regenerate game LODs.
- Khronos validator 2.0.0-dev.3.10 found zero errors in the dense source, both edited GLBs, the swimmer, Beagle and moth. Each Blender export had one NODE_SKINNED_MESH_NON_ROOT warning on node 44. The other four files had no warnings. Packaged motion samples compared with Three.js through rust/tools/three_motion_parity.mjs passed all nine clip/file pairs with maximum reported position error below 0.000001 m, tolerance 0.0001 m.

## Disposable staging only

Use `python3 /path/to/verification/phase9_disposable.py /path/to/clean-source /path/to/extracted-package`. The script accepts no brief and never starts, scores or records an author. It creates temporary folders outside the checkout and checks the frozen JSON hashes before and after. Both Linux targets and [native Windows](https://github.com/nsb1014/globberator/actions/runs/50909586350/job/157150509839) passed. The [Windows workflow](https://github.com/nsb1014/globberator/blob/adfbd75d2683d1a555e7ed9dc5915427ae4ec54f/.github/workflows/phase9-disposable.yml) repeated both package suites, then ran the disposable probe and verified the published v0.1.1 Windows ZIP against SHA-256 `b4acaa7068c7451bfae02a2c0ae0c0120cd402530950babc630e18e5e53cfea9`. That previous executable rebuilt the moth into a separate output directory and the original recipe hash stayed unchanged.

[Earlier Windows builds on ad74593](https://github.com/nsb1014/globberator/tree/15fce87a2207ddcb2e56830fc928ec4fe800d9ba/verification) produced different executable and ZIP hashes on repeat. Retain and hash the exact archives selected for independent review.

Stock prepare selected public cat only. It rejected an invented external ID. It copied repository AGENTS.md and bin/globberator without an adjacent library. That path is extensionless even on Windows. A successful development-machine lookup can fall back to the compiled checkout path. A prepared public pack must remain unchanged because the runner checks its context digest.

In a separate directory the probe copied the entire extracted package into bin, kept the native executable name, copied package AGENTS.md to workspace, copied a disposable BRIEF.json byte for byte, and created empty delivery. It verified the executable digest, all 1,016 locked files, version and hoof search in a minimal environment. The guide SHA-256 was `a134b8fbaf52a75715dad9303f92913ed0b6aac45f492351afe91c0099535ebf`. The disposable brief SHA-256 was `c4ed79ea9c3ea9d53c7e2d5e0c6395eb903c8fb3533686a891b725dcbfc706a7`.

The independent custodian still needs sealed input, an isolated machine for each target with no checkout or inherited developer paths, verified package archives and a runner that records external brief identity and package context without changing frozen astra-medium-2. The current public prepare/start/score flow cannot register such an external first run. Keep the author blind to the source, scoring and other runs. Preserve model gpt-6.3-astra, medium effort and 120-minute wall clock. No real holdout was selected or run.
