# Local verifier baseline, 2026-12-31

All 27 cold verification requests matched their expected game-over tick,
duration and final score. The sample uses one full game per edition, repeated
three times with the same recorded cabinet inputs. It does not measure
variability between different games. No ranking entries were created.

| Edition | Score | Game ms | CPU ms | Elapsed ms | Peak MiB | Est. USD per verification |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 (Sega 1995) [UnclePaulie VR v2.1.4] | 57260480 | 71400 | 11953 | 12454 | 678 | 0.000570072 |
| Attack from Mars (Midway 1995) [Classic JPSalas v7.0.0] | 140165840 | 88440 | 15438 | 15243 | 251 | 0.000729035 |
| Circus (Gottlieb 1980) [UnclePaulie and Armyaviation VLM v2.0] | 31060 | 33640 | 6391 | 7411 | 884 | 0.000315121 |
| F-14 Tomcat (Williams 1987) [Prueba PHPR 10.9] | 37640 | 53160 | 6281 | 6116 | 515 | 0.000296652 |
| F-14 Tomcat (Williams 1987) [v1.0] | 26540 | 52120 | 6250 | 6108 | 516 | 0.000294054 |
| F-14 Tomcat (Williams 1987) [VPW Mod v1.0] | 19440 | 48760 | 8392 | 9270 | 969 | 0.000408480 |
| Medieval Madness (Williams 1997) [VPW v1.0.1] | 1110100 | 72820 | 23594 | 26408 | 1795 | 0.001151208 |
| Terminator 2 - Judgment Day (Williams 1991) [Bigus Mod v3.0] | 1262430 | 55640 | 6109 | 6468 | 606 | 0.000293446 |
| Terminator 2 - Judgment Day (Williams 1991) [g5k v1.25] | 3252000 | 52740 | 7281 | 8536 | 956 | 0.000359780 |

CPU, elapsed time and cost are medians. Peak memory is the highest process
RSS across the three runs. CPU sums all threads, so it can exceed elapsed
time. The large VPB for Medieval Madness reached 1,795 MiB. Avoid running
two machines at once in a single instance.

The equal-weight estimate is USD 0.491 per 1,000 similar requests. This is
an extrapolation from a Ryzen 5 5600X on Windows with Node 24.18.0, local
VPB streams and a 4 GB Fluid Compute pricing model for iad1. The memory
setting was used for billing estimates only. No Vercel deployment, live R2
transfer or invoice measurement was involved.

Rules revision `7ecab0a2a0a8c6c762485d6e03165d20b523e17a6322c1ffb7d92f3bf579a7b9`.
See the [benchmark instructions and exclusions](../verifier/README.md) for
the reproduction procedure and pricing sources.
