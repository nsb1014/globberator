# Phase D comparison review

Historical family comparison. Read when adding or revising a family in this group.

**Decision.** Retain all 328 active families. Each entry in [part_comparisons.json](../../../globberator/data/part_comparisons.json) now names at least one active alternative and explains the selection. The five separately mounted feet introduced after the initial Phase A audit and the tarsal hook are included in the active population.

**Catalog screen.** Blender 4.3.2 built all 328 default parts with the same finished regions used for standalone library meshes. For each part we pooled the emitted vertices across pieces, centered their bounds, divided by the extent along each axis, ordered axes by mean squared coordinate, rounded to 0.00001 of normalized extent, then sorted and hashed the coordinate triples. All 328 hashes differed. This screens for copied vertex clouds across translation and resizing. Remeshing or a change of pose can produce a different hash for comparable anatomy, so the selection decisions also use the source builders, controls, attachment data, Phase A audit and focused clay comparisons.

![Swimming feet, bearing surfaces and dorsal rows](rows_feet.jpg)

| Family comparison | Selection at the default or indicated control setting |
| --- | --- |
| Webbed frog feet | The five small tips on the long-reaching jumping foot, `foot_anuran`, project just beyond its broad membrane. `foot_webbed_long` has prominent rounded pads, a deeper scallop and separate controls for four or five rays and membrane reach. |
| Other swimming feet | The hallux contributes a short inner edge to the four-toed `totipalmate_hallux_swim_web`. Each forward ray in `individually_lobate_swim_toes` has free-edged lobes. `rotating_hindflipper_foot` has a broad, continuous flipper blade rotating at the ankle. |
| Hard hoof and closed boot | The default `foot_hoof` bears on two flat, separate lobes. Setting split to zero makes one smooth flat sole. The `hoof_frog_heel_assembly` underside has a perimeter wall, concavity, tapered frog and paired heel buttresses. |
| Cushioned soles | `splayed_two_toe_sole` has two nail-tipped lobes joined behind the cleft. `nail_rim_cushion_foot` presents one broad pad bounded by several short nails. |
| Dorsal rows | `crest_dorsal` has numerous pointed scales on a shared rail. The three `segmented_spinelet_dorsal` modules each carry a leading spine and trailing web. `serial_caudal_finlets` has two opposed rows of eight small blades with separate roots and gaps. |
| Other spine rows | `interlocking_dorsal_spines` has a large spine and a shorter locking spine over one trough. `paired_to_single_caudal_scute_crest` tapers from two side-by-side scute rows to one, all on the same side of the tail. |

![Median fins, wing mounts, supporting feet and pincers](fins_wings_tips.jpg)

| Family comparison | Selection at the default or indicated control setting |
| --- | --- |
| Median fins | At equal physical scale the dolphin dorsal has a longer root chord. The two generic profiles illustrate two values of the same sweep control. The ventral control also allows the generic foil to project under the body. |
| Bat wings | The surface wing has a single skin mount and struts fanning from a wrist-like corner. The flight limb has a shoulder-to-wrist chain, curved digit spars and a free thumb. Each is shown face-on in its own local frame. |
| Avian feet | The walking foot has long splayed rays with small terminal hooks. The raptorial foot has substantial curved claws and adjustable grip. |
| Paws | The compact digitigrade paw has four rounded toes and optional medial dewclaw. The padded paw has a separate raised central pad and adjustable digital pad count and spread. |
| Pincers | The generic pincer has narrow smooth opposed tips. The crescent claw has recurved tips and inner teeth. The third choice is a whole reaching limb with a chela. |

All panels show default builds except the explicitly labeled control variants. The median-fin panels share one orthographic frame width of 0.72 library units. The other panels fit the individual part to the tile for inspection. A fresh reviewer independently distinguished the swimming feet, undersides, dorsal rows and pincer silhouettes. The close match between the two generic fin panels was expected for a sweep change on one family. The initial oblique view of the surface wing was edge-on, so both wing panels were replaced with face-on views. These isolated panels document the choices between families. The mounted Phase D fixtures cover attachment questions separately.
