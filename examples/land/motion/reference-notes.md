# Beagle motion notes

One note per action, in the [custom motion](../../../docs/custom-motion.md#source-references) format. The side-on Beagle conformation photo gives this model's dimensions. The motion references show other dogs, so breed differences, projection and unknown exposure intervals rule out taking Beagle cadence or joint angles from them. Ground: level, Z = 0. Root: native clips play in place with travel recorded separately; recover the travel before judging support drift.

Muybridge plates: Eadweard Muybridge, *Animal Locomotion*, University of Pennsylvania, 1887, mastiff "Dread". Scans from USC Libraries Special Collections via Wikimedia Commons, public domain. The playback rate of the reconstructed sequences is an inspection choice, not a measurement.

## walk

Sources: Plate 704 ([scan](https://commons.wikimedia.org/wiki/File:Dog_Dread_walking_(rbm-QP301M8-1887-704).jpg), SHA-256 `990b0f1458acfb5668862ff4340aa4d0391d17d05829b45bd1e87e5b50716984`); Catavitello, Ivanenko & Lacquaniti 2015, Dog S trial 17, 60 fps ([paper and CC BY data](https://doi.org/10.1371/journal.pone.0133936), [S1 dataset](https://journals.plos.org/plosone/article/file?type=supplementary&id=info:doi/10.1371/journal.pone.0133936.s001)); six-dog comparative study ([methods, Figure 3](https://pmc.ncbi.nlm.nih.gov/articles/PMC4517757/)).
Phases: Plate 704 row 1 c1–c3, an extended forepaw carries the shoulder while the other forelimb lifts. c4–c6, the recovering forepaw passes and reaches for the floor. Row 3 shows the other side of the transfer. Rows 2 and 4 (rear view) show hind-foot clearance.
Expectations: lateral-sequence walk, each forepaw landing about 16% of a cycle after the hind paw on the same side, then the opposite pair half a cycle later. Stance 60% of the cycle. Four staggered footfalls, visible swing, limited body heave. Track the same planted sole surface in travel-corrected world space. Loop.
Inferred: a small torso shift and coupled roll toward the loaded side (amplitude is an animation choice). The phase lag is a chosen fit, not measured on the pictured dog.
Unknowns: Beagle cadence; ground-reaction forces.

## run (gallop)

Sources: Plate 707, side view ([scan](https://commons.wikimedia.org/wiki/File:Dog_Dread_galloping_(rbm-QP301M8-1887-707).jpg), SHA-256 `ea033963fa7af1d007133cfd776ed502d672dacea18672ee8ba594a21a4d4cd5`, [NGA catalogue](https://www.nga.gov/artworks/167096-plate-number-707-dread-galloping)); Catavitello et al. Dog S trial 23; greyhound slow-motion film. Full study: [bound-reference.md](bound-reference.md).
Phases: frame 3, the hind legs pass beneath the body while the forelegs reach. Frame 5, hind extension. Frame 6, foreleg load with trailing hind feet. Frame 8, gathering.
Expectations: four staggered footfalls, a long reaching shape, gathered suspension. Each support audited with its own planted surface. Loop.
Inferred: a shorter stride and less spinal flexion than the greyhound, to suit a compact Beagle. Timing and angular amplitudes are authored.
Unknowns: Beagle gallop timing.

## fast trot (native, historical release)

Sources: Plate 705, front oblique rows 1–2 and rear oblique rows 3–4 ([scan](https://commons.wikimedia.org/wiki/File:Dog_Dread_trotting_(rbm-QP301M8-1887-705).jpg), SHA-256 `7314d2c31f10cc44fcb8891d3b5a807877fd3bacbd59fa1b86940ab65a2c28a4`, [NGA catalogue](https://www.nga.gov/artworks/221203-plate-number-705-dog-trotting-mastiff-dread)). The catalogue describes the trot as interrupted, so the plate is used only as a phase comparison.
Phases: r1c2–c4, the raised forefoot unfolds, reaches and drops while the opposite foreleg takes weight. r2c1–c5, support has switched sides.
Expectations: alternating diagonal support pairs; faster recovery and shorter stance than the walk. Compare each pair separately.
Unknowns: cadence.

## idle

Sources: the standing Beagle photograph; library sheet `pawed_quadruped.standing`.
Expectations: supporting feet stable (`max_drift` 0.005); gentle chest and head motion. Loop.
Inferred: breathing amplitude and period are artistic choices.

## sniff

Sources: scent-detection review distinguishing airborne sampling with a raised muzzle from tracking close to the ground ([Frontiers 2016](https://www.frontiersin.org/journals/veterinary-science/articles/10.3389/fvets.2016.00096/full)). No footage of this dog sniffing was available.
Phases: the dog turns slightly, lowers its muzzle toward a point in front, investigates twice, then straightens.
Expectations: the neck leads the turn; head and ear connections stay continuous at the lowest muzzle; paws stay planted; the clip ends in its opening pose. One-shot.
Inferred: a staged, stationary change of attention. The two dips are repeated sampling of one location, not individual breaths.
Unknowns: sniff frequency.

## Details

- **Catavitello et al. (2015), all six subjects' supplied trials:** 30 walking hind cycles each contained exactly one same-side fore touchdown, with a median delay of 14.3% of the cycle and hind stance of 59.2%. 45 trot cycles gave 45.2% and 41.9%. The values come directly from the supplied touchdown parse. Strides from the same dog are repeated measures.
- **Comparison chart:** uses Dog S trials 17 (walk) and 23 (gallop). The gallop panel starts at frame 33, the first hind touchdown. The 25-frame cycle ends just before the next trailing hind touchdown. Model rows come from the gait schedules in the final build report.
- **Six-dog study:** observed lateral walking sequences, with 58% as the reference walking stance duration.
- **Breed corroboration:** a marker-based treadmill study of young and older Beagles trotting ([study](https://pmc.ncbi.nlm.nih.gov/articles/PMC5746446/)). Limb angle curves are in Figures 2 and 3; the young sample trotted at 1.8 m/s. No cadence or scale was transferred.
- **Excluded:** a 9-second rear-view film of small dogs in Yoyogi Park (Nesnad, 2024, CC BY-SA 4.0, [film](https://commons.wikimedia.org/wiki/File:Pro_dog_walker_-_Tokyo_-_2024_Nov_1.webm)). Overlapping paws and coats make support transitions ambiguous.
- **Original release:** the first native walk planted near hind, far fore, far hind, near fore. The current private walk corrects this to the lateral sequence above.
